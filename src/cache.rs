//! The per-dimension cache of target-block positions.
//!
//! One entry per loaded chunk column: the world positions of the target blocks
//! inside it. The roster is built from `level_chunk_deltas` polls (which cover
//! singleplayer, unlike the client chunk hooks) and kept exact by
//! `client_block_changed`; everything is dropped when the level closes or the
//! dimension changes.
//!
//! The transitions below are pure functions over plain keys and the SDK's own
//! `SectionData`, so they are unit-testable without a running game. The fold
//! of a real `ChunkDeltas` poll (which the game constructs, and whose types
//! are `#[non_exhaustive]`) happens in `lib.rs`.

use std::collections::{HashMap, VecDeque};

use mod_api::SectionData;

use crate::config::{palette_entry_is_barrier, palette_entry_is_target};

/// World-space positions of target blocks in one loaded chunk column, tagged
/// with whether each position is a barrier block (which gets the procedural
/// texture) or another invisible block (solid color only).
pub type ChunkHits = Vec<([i32; 3], bool)>;

/// The mod's cache state for the one client level currently shown.
#[derive(Default)]
pub struct CacheState {
    /// The client level's dimension name, while a level is open.
    pub dimension: Option<String>,
    /// The level handle for that dimension; `None` while stale or not yet fetched.
    pub level: Option<mod_api::LevelRef>,
    /// The chunk-delta journal cursor; `None` until the first full snapshot.
    pub cursor: Option<mod_api::ChunkDeltaCursor>,
    /// Chunk column key -> world positions of target blocks in it.
    pub chunks: HashMap<[i32; 2], ChunkHits>,
    /// Chunk columns waiting to be scanned, oldest first. A column may appear
    /// more than once; re-scanning an already-current column is harmless.
    pub scan_queue: VecDeque<[i32; 2]>,
}

impl CacheState {
    /// Drop everything: a new level, a dimension change or a world exit
    /// invalidates the whole cache.
    pub fn reset(&mut self) {
        self.chunks.clear();
        self.scan_queue.clear();
        self.cursor = None;
        self.level = None;
        self.dimension = None;
    }

    /// Discard the roster and the scan queue: the start of a full snapshot,
    /// which replaces every loaded key at once.
    pub fn clear_roster(&mut self) {
        self.chunks.clear();
        self.scan_queue.clear();
    }

    /// Queue a loaded or updated column for scanning.
    pub fn queue_chunk(&mut self, pos: [i32; 2]) {
        self.scan_queue.push_back(pos);
    }

    /// Drop a removed column from the roster. A queued scan of it finds the
    /// column unloaded and skips it.
    pub fn drop_chunk(&mut self, pos: [i32; 2]) {
        self.chunks.remove(&pos);
    }

    /// True when a column's hits are known (scanned or updated in place).
    pub fn is_cached(&self, pos: [i32; 2]) -> bool {
        self.chunks.contains_key(&pos)
    }
}

/// The chunk column key `[x >> 4, z >> 4]` of a block position.
///
/// The arithmetic shift floors, so negative coordinates land in the column
/// vanilla numbers them (block -1 is in chunk -1, which spans -16..=-1).
pub fn chunk_key(pos: [i32; 3]) -> [i32; 2] {
    [pos[0] >> 4, pos[2] >> 4]
}

/// Scan one section for target blocks and return their world positions,
/// tagged with whether each is a barrier block.
///
/// `chunk` is the column's `[x, z]` in chunks and `section.y` the section's y
/// as `SectionPos` reads it. Cells are visited in vanilla's
/// `(y << 8) | (z << 4) | x` order. Palette entries carry properties
/// (`minecraft:oak_stairs[facing=north]`); [`palette_entry_is_target`]
/// compares only the block part. A section whose palette holds no target
/// block returns empty without reading its 4096 cells, so the tick's scan
/// loop allocates nothing per section — only the hit list, which becomes the
/// cache entry itself.
pub fn scan_section(section: &SectionData, chunk: [i32; 2]) -> ChunkHits {
    if !section
        .block_palette
        .iter()
        .any(|e| palette_entry_is_target(e))
    {
        return ChunkHits::new();
    }
    let mut hits = ChunkHits::new();
    let base_x = chunk[0] * 16;
    let base_z = chunk[1] * 16;
    let base_y = section.y * 16;
    for ly in 0..16i32 {
        for lz in 0..16i32 {
            let row = ((ly << 8) | (lz << 4)) as usize;
            for lx in 0..16i32 {
                let cell = match section.blocks.get(row + lx as usize) {
                    Some(&palette) => palette as usize,
                    None => continue,
                };
                let entry = match section.block_palette.get(cell) {
                    Some(entry) => entry,
                    None => continue,
                };
                if !palette_entry_is_target(entry) {
                    continue;
                }
                let is_barrier = palette_entry_is_barrier(entry);
                hits.push(([base_x + lx, base_y + ly, base_z + lz], is_barrier));
            }
        }
    }
    hits
}

/// Scan every section of a loaded chunk column into one hit list.
///
/// Sections with no target block in their palette contribute nothing.
pub fn scan_chunk(sections: &[SectionData], chunk: [i32; 2]) -> ChunkHits {
    let mut hits = ChunkHits::new();
    for section in sections {
        hits.extend(scan_section(section, chunk));
    }
    hits
}

/// Remove one position from a chunk's hits, swapping the last into its slot.
/// Matches by position only, ignoring the barrier tag. True when the position
/// was there.
pub fn remove_hit(hits: &mut ChunkHits, pos: [i32; 3]) -> bool {
    if let Some(i) = hits.iter().position(|&(p, _)| p == pos) {
        let last = hits.len() - 1;
        hits.swap(i, last);
        hits.pop();
        true
    } else {
        false
    }
}

/// Add one position to a chunk's hits unless it is already there.
/// Matches by position only, ignoring the barrier tag. `is_barrier` tags
/// whether the block at `pos` is a barrier (textured) or another target
/// (solid color). True when the position was added.
pub fn add_hit(hits: &mut ChunkHits, pos: [i32; 3], is_barrier: bool) -> bool {
    if hits.iter().any(|&(p, _)| p == pos) {
        false
    } else {
        hits.push((pos, is_barrier));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal section: `palette` entries, `cells` as `(cell_index, palette_index)`.
    /// `SectionData` is exhaustive with public fields, so tests can build it.
    /// Empty cells reference a palette entry that is *not* a target block,
    /// so scans count only the cells a test places deliberately.
    fn section(y: i32, palette: &[&str], cells: &[(usize, u16)]) -> SectionData {
        let filler = palette
            .iter()
            .position(|entry| !palette_entry_is_target(entry))
            .unwrap_or(0) as u16;
        let mut blocks = vec![filler; 4096];
        for &(index, palette_index) in cells {
            blocks[index] = palette_index;
        }
        SectionData {
            y,
            block_palette: palette.iter().map(|s| s.to_string()).collect(),
            blocks,
            // The rest (counts, biomes, light) stays at its default: the
            // scans read only the palette and the cells. A field added to
            // `SectionData` in a later game build lands here without edits.
            ..Default::default()
        }
    }

    #[test]
    fn chunk_key_floors_negative_coordinates() {
        assert_eq!(chunk_key([0, 64, 0]), [0, 0]);
        assert_eq!(chunk_key([15, 0, 15]), [0, 0]);
        assert_eq!(chunk_key([16, 0, 0]), [1, 0]);
        assert_eq!(chunk_key([-1, 0, -1]), [-1, -1]);
        assert_eq!(chunk_key([-16, 0, -17]), [-1, -2]);
        assert_eq!(chunk_key([-17, 0, 16]), [-2, 1]);
    }

    #[test]
    fn palette_entry_matches_only_targets() {
        // Property suffixes are ignored: only the block part identifies a target.
        assert!(palette_entry_is_target("minecraft:barrier"));
        assert!(palette_entry_is_target(
            "minecraft:structure_void[facing=up]"
        ));
        assert!(!palette_entry_is_target("minecraft:stone"));
        assert!(!palette_entry_is_target(
            "minecraft:oak_stairs[facing=north]"
        ));
    }

    #[test]
    fn scan_section_finds_targets_in_vanilla_order() {
        // Cell (ly=2, lz=3, lx=1) -> index (2 << 8) | (3 << 4) | 1 = 561.
        // The target carries a property, so this also pins property stripping.
        let s = section(
            4,
            &["minecraft:stone", "minecraft:structure_void[facing=up]"],
            &[(561, 1)],
        );
        let hits = scan_section(&s, [2, 5]);
        assert_eq!(hits, vec![([2 * 16 + 1, 4 * 16 + 2, 5 * 16 + 3], false)]);
    }

    #[test]
    fn scan_section_skips_palletes_without_targets() {
        let s = section(
            4,
            &["minecraft:stone", "minecraft:oak_stairs[facing=north]"],
            &[(0, 0)],
        );
        assert!(scan_section(&s, [0, 0]).is_empty());
    }

    #[test]
    fn scan_chunk_merges_sections() {
        let a = section(0, &["minecraft:stone", "minecraft:barrier"], &[(0, 1)]);
        let b = section(1, &["minecraft:stone", "minecraft:light"], &[(1, 1)]);
        let hits = scan_chunk(&[a, b], [0, 0]);
        assert_eq!(hits.len(), 2);
        assert!(hits.contains(&([0, 0, 0], true))); // barrier
        assert!(hits.contains(&([1, 16, 0], false))); // light
    }

    #[test]
    fn add_and_remove_hits() {
        let mut hits = ChunkHits::new();
        assert!(add_hit(&mut hits, [1, 2, 3], false));
        assert!(!add_hit(&mut hits, [1, 2, 3], true)); // duplicate
        assert!(add_hit(&mut hits, [4, 5, 6], true));
        assert!(remove_hit(&mut hits, [1, 2, 3]));
        assert_eq!(hits, vec![([4, 5, 6], true)]); // swap-remove kept the rest
        assert!(!remove_hit(&mut hits, [9, 9, 9]));
    }

    #[test]
    fn queue_and_drop_track_the_roster() {
        let mut state = CacheState::default();
        state.queue_chunk([1, 2]);
        state.queue_chunk([1, 2]); // duplicates are harmless
        assert_eq!(state.scan_queue.len(), 2);
        assert!(!state.is_cached([1, 2]));
        // A scan lands:
        state.chunks.insert([1, 2], vec![([16, 64, 32], false)]);
        assert!(state.is_cached([1, 2]));
        state.drop_chunk([1, 2]);
        assert!(!state.is_cached([1, 2]));
        // The queued copies remain; scanning one of them finds the column gone.
        assert_eq!(state.scan_queue.len(), 2);
    }

    #[test]
    fn clear_roster_and_reset() {
        let mut state = CacheState {
            dimension: Some("minecraft:overworld".to_string()),
            ..Default::default()
        };
        state.chunks.insert([3, 4], vec![([48, 64, 64], true)]);
        state.scan_queue.push_back([7, 8]);
        // A new level handle clears the roster but keeps the dimension: the
        // load/unload hooks own it, and `client_block_changed` events must
        // keep matching the cached level's dimension while the roster rebuilds.
        state.clear_roster();
        assert!(state.chunks.is_empty());
        assert!(state.scan_queue.is_empty());
        assert_eq!(state.dimension.as_deref(), Some("minecraft:overworld"));
        // reset drops all, including the dimension.
        state.reset();
        assert!(state.dimension.is_none());
        assert!(state.level.is_none());
        assert!(state.cursor.is_none());
    }
}
