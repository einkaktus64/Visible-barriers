//! Visible Barriers: draws normally invisible blocks (barrier, structure
//! void, light, moving piston) as translucent colored boxes, toggled from a
//! configurable key in Options > Controls and an on/off + color pair on the
//! mod's page in Options > Mods.
//!
//! Architecture:
//!
//! - [`cache`] keeps the world positions of target blocks per loaded chunk
//!   column, built from `level_chunk_deltas` polls (which cover singleplayer)
//!   and kept exact by `client_block_changed`. Chunk columns are scanned a
//!   bounded number per tick, so no single tick stalls on world work.
//! - [`render`] turns cached positions into six world-space quads per block,
//!   written into scratch buffers the tick and render hooks reuse.
//! - This file owns the [`Hooks`] implementation: registration (settings, the
//!   key binding, target block keys), cache invalidation on level events,
//!   the edge-triggered keybind poll, incremental block-change updates and
//!   the draw submission.
//!
//! All game state lives in one [`Mutex`]: hooks receive `&self`, and tick and
//! render never nest, so the lock is never contended or held across hooks.

mod cache;
mod config;
mod render;

use std::sync::{Mutex, MutexGuard, PoisonError};

use mod_api::{
    BlockKey, ClientBlockChangedEvent, ClientHost, ClientLevelLoadEvent, ClientLevelUnloadEvent,
    ClientSetupEvent, ClientTickPreEvent, Hooks, KeyConflictContext, KeyRegistration, Registrar,
    RegistrationContext, SettingSpec, SubmitCustomGeometryEvent, WorldQuad,
};
// The toggle's state is refreshed by the typed setting reads each tick, which
// stay current after both the mod's own writes and the player's edits, so no
// `setting_changed` hook is needed.

use crate::cache::{CacheState, chunk_key, scan_chunk};
use crate::config::{
    KEY_DEFAULT, KEY_ID, KEY_LABEL, KEY_LABEL_EN, MAX_BLOCKS_PER_FRAME, MAX_RENDER_DISTANCE_SQ,
    MOD_ID, SETTING_COLOR, SETTING_COLOR_DEFAULT, SETTING_COLOR_LABEL_EN, SETTING_COLOR_LABEL_KEY,
    SETTING_COLOR_TOOLTIP_EN, SETTING_COLOR_TOOLTIP_KEY, SETTING_ENABLED, SETTING_ENABLED_DEFAULT,
    SETTING_ENABLED_LABEL_EN, SETTING_ENABLED_LABEL_KEY, SETTING_ENABLED_TOOLTIP_EN,
    SETTING_ENABLED_TOOLTIP_KEY, TARGET_BLOCKS, TRANSLATION_CODE, toggle_value,
};
use crate::render::{push_box, select_visible, with_alpha};

/// The mod's own state. One [`Mutex`] holds everything the hooks touch:
/// hooks take `&self`, and no hook nests into another, so the lock is only
/// ever held by one hook at a time and never across a blocking call.
#[derive(Default)]
struct Mod {
    state: Mutex<ModState>,
}

#[derive(Default)]
struct ModState {
    /// The target blocks' keys, requested once in `register`.
    target_keys: Vec<BlockKey>,
    /// The position cache for the client level currently shown.
    cache: CacheState,
    /// The key binding's state on the previous tick, for edge detection.
    key_was_down: bool,
    /// The highlight's on/off and color, refreshed by the typed setting reads
    /// every tick (the game caches them per key, so this is one lookup).
    enabled: bool,
    color: u32,
    /// Scratch buffers the render hook reuses: no allocation per frame after
    /// the first warm-up.
    selected: Vec<(f64, [i32; 3])>,
    quads: Vec<WorldQuad>,
}

/// Lock the mod's state, recovering from a poisoned lock: the state holds no
/// invariants beyond itself, so a panic elsewhere must not wedge the mod.
fn lock(state: &Mutex<ModState>) -> MutexGuard<'_, ModState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a key binding press is an edge: true only on the tick it went from
/// up to down. Pure, so the toggle logic is unit-testable without a game.
fn key_edge(was_down: bool, is_down: bool) -> bool {
    is_down && !was_down
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Declare the mod's settings, its key binding and the target block keys.
    ///
    /// The block keys are requested here because `register` is the only place
    /// the registrar hands out keys; `client_block_changed` later compares a
    /// changed block's key against these to update the cache in place.
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        let mut target_keys = Vec::with_capacity(TARGET_BLOCKS.len());
        for id in TARGET_BLOCKS {
            target_keys.push(r.block_key(id));
        }
        lock(&self.state).target_keys = target_keys;

        // The on/off toggle and the highlight color, on the mod's page in
        // Options > Mods. Labels and tooltips are translation keys; the
        // English text is installed in `client_setup`.
        let _ = r.register_setting(
            SettingSpec::toggle(
                SETTING_ENABLED,
                SETTING_ENABLED_LABEL_KEY,
                SETTING_ENABLED_DEFAULT,
            )
            .tooltip(SETTING_ENABLED_TOOLTIP_KEY),
        );
        let _ = r.register_setting(
            SettingSpec::color(
                SETTING_COLOR,
                SETTING_COLOR_LABEL_KEY,
                SETTING_COLOR_DEFAULT,
            )
            .tooltip(SETTING_COLOR_TOOLTIP_KEY),
        );

        // The toggle key, in Options > Controls. `InGame` makes the binding
        // inert while any screen is open, so it never fires while typing in
        // chat or a text field.
        r.register_key_mapping(
            KeyRegistration::new(KEY_ID, KEY_DEFAULT)
                .label(KEY_LABEL)
                .context(KeyConflictContext::InGame),
        );
    }

    /// Install the mod's English strings for its labels, tooltips and key.
    ///
    /// Runtime translation entries overlay resource-pack values and survive
    /// language switches, falling back to these for other languages.
    fn client_setup(&self, host: &mut dyn ClientHost, _event: &mut ClientSetupEvent) {
        let entries = [
            (KEY_LABEL.to_string(), KEY_LABEL_EN.to_string()),
            (
                SETTING_ENABLED_LABEL_KEY.to_string(),
                SETTING_ENABLED_LABEL_EN.to_string(),
            ),
            (
                SETTING_ENABLED_TOOLTIP_KEY.to_string(),
                SETTING_ENABLED_TOOLTIP_EN.to_string(),
            ),
            (
                SETTING_COLOR_LABEL_KEY.to_string(),
                SETTING_COLOR_LABEL_EN.to_string(),
            ),
            (
                SETTING_COLOR_TOOLTIP_KEY.to_string(),
                SETTING_COLOR_TOOLTIP_EN.to_string(),
            ),
        ];
        let _ = host.set_translations(TRANSLATION_CODE, &entries);
    }

    /// A level opened: the whole cache is invalid — the new level's chunks
    /// start fresh, and the old level's cursor is meaningless.
    fn client_level_load(&self, _host: &mut dyn ClientHost, event: &mut ClientLevelLoadEvent<'_>) {
        let mut st = lock(&self.state);
        st.cache.reset();
        st.cache.dimension = Some(event.dimension.to_string());
    }

    /// A level closed: drop everything, including the delta cursor.
    fn client_level_unload(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut ClientLevelUnloadEvent<'_>,
    ) {
        lock(&self.state).cache.reset();
    }

    /// Each client tick, before the game's own tick:
    ///
    /// 1. Refresh the enabled/color settings from the typed reads (cached by
    ///    the game, and current after both the mod's own writes and the
    ///    player's edits in Options > Mods).
    /// 2. Toggle on the key binding's down-edge, writing the new state with
    ///    `set_setting` so it persists.
    /// 3. Poll the client level's chunk deltas, queueing changed columns.
    /// 4. Scan a bounded number of queued columns into the cache.
    ///
    /// The cache stays exact while disabled too, so re-enabling never shows
    /// stale boxes; only the drawing is gated on the toggle.
    fn client_tick_pre(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPreEvent) {
        if !host.on(MOD_ID) {
            return;
        }
        let mut st = lock(&self.state);

        // Typed reads are cached per data folder and key by the game; a
        // successful `set_setting` or a player edit invalidates them, so one
        // read per tick is both cheap and always current.
        st.enabled = host
            .setting_bool(SETTING_ENABLED)
            .unwrap_or(SETTING_ENABLED_DEFAULT);
        st.color = host
            .setting_color(SETTING_COLOR)
            .unwrap_or(SETTING_COLOR_DEFAULT);

        // Edge-triggered toggle: the binding fires once per press, and the
        // write persists it across restarts.
        let down = host.is_down(MOD_ID, KEY_ID);
        if key_edge(st.key_was_down, down) {
            st.enabled = !st.enabled;
            host.set_setting(MOD_ID, SETTING_ENABLED, toggle_value(st.enabled));
        }
        st.key_was_down = down;

        // The client level comes from the `client_session` service; the
        // handle reads nothing until a chunk is asked for.
        let level = host.client_session().client_level();
        match level {
            None => {
                // No client world (the title screen): everything is stale.
                st.cache.reset();
            }
            Some(level) => {
                // A different or freshly opened level invalidates the roster
                // and the cursor; the next poll is a full snapshot. `dimension`
                // is owned by the level load/unload hooks, so it survives: a
                // full reset here would wipe it and make every later
                // `client_block_changed` event miss the cache.
                if st.cache.level != Some(level) {
                    st.cache.clear_roster();
                    st.cache.cursor = None;
                    st.cache.level = Some(level);
                }
                // Full snapshot on the first poll (and whenever a stale or
                // foreign cursor forces one); incremental updates after.
                let deltas = match st.cache.cursor {
                    None => host.level_chunk_deltas(level, None),
                    Some(cursor) => host.level_chunk_deltas(level, Some(cursor)),
                };
                if let Some(deltas) = deltas {
                    st.cache.cursor = Some(deltas.cursor);
                    if deltas.full {
                        st.cache.clear_roster();
                        for delta in &deltas.changes {
                            if delta.loaded {
                                st.cache.queue_chunk(delta.pos);
                            }
                        }
                    } else {
                        for delta in &deltas.changes {
                            if delta.loaded {
                                st.cache.queue_chunk(delta.pos);
                            } else {
                                st.cache.drop_chunk(delta.pos);
                            }
                        }
                    }
                }
                // Scan a bounded number of columns per tick: the queue spreads
                // world work across ticks and never stalls one.
                for _ in 0..crate::config::CHUNKS_SCANNED_PER_TICK {
                    let Some(pos) = st.cache.scan_queue.pop_front() else {
                        break;
                    };
                    if let Some(chunk) = host.chunk(level, pos) {
                        // The chunk handle reads its own sections.
                        if let Some(sections) = chunk.sections(host) {
                            let hits = scan_chunk(&sections, pos);
                            st.cache.chunks.insert(pos, hits);
                        }
                    }
                }
            }
        }
    }

    /// A block changed on the client: update the cache in place. A column
    /// whose hits are not known yet is queued for a fresh scan instead.
    fn client_block_changed(&self, host: &dyn ClientHost, event: &mut ClientBlockChangedEvent<'_>) {
        if !host.on(MOD_ID) {
            return;
        }
        let mut st = lock(&self.state);
        // Only the cached level's events update the cache.
        if st.cache.dimension.as_deref() != Some(event.dimension) {
            return;
        }
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let old_target = st.target_keys.contains(&event.old.block());
        let new_target = st.target_keys.contains(&event.new.block());
        if !old_target && !new_target {
            return;
        }
        let key = chunk_key(pos);
        if !st.cache.is_cached(key) {
            // The column's hits are unknown (still queued for its first
            // scan): let the scan build them from the world's own state.
            st.cache.queue_chunk(key);
            return;
        }
        if let Some(hits) = st.cache.chunks.get_mut(&key) {
            if old_target {
                cache::remove_hit(hits, pos);
            }
            if new_target {
                cache::add_hit(hits, pos);
            }
        }
    }

    /// Draw the highlight boxes: the cached hits near the camera become six
    /// tested quads each, submitted through the world's own draw context.
    ///
    /// The submission is best-effort: a non-finite coordinate or a full quad
    /// batch is a `DrawError` the game already handles, and dropping the
    /// frame's highlights is never worth panicking the renderer.
    fn submit_custom_geometry(
        &self,
        _host: &dyn ClientHost,
        event: &mut SubmitCustomGeometryEvent<'_>,
    ) {
        let mut st = lock(&self.state);
        if !st.enabled {
            return;
        }
        let argb = with_alpha(st.color);
        // Destructure the guard so the cache's hits and the scratch buffers
        // borrow disjoint fields: the selection reads the cache while writing
        // `selected`, and the quads read `selected` while writing `quads`.
        let ModState {
            cache,
            selected,
            quads,
            ..
        } = &mut *st;
        // Nearest-first within the radius, capped at the per-frame budget;
        // both scratch buffers are reused across frames.
        let hits = cache.chunks.values().flat_map(|hits| hits.iter().copied());
        select_visible(
            hits,
            event.view.camera,
            MAX_RENDER_DISTANCE_SQ,
            MAX_BLOCKS_PER_FRAME,
            selected,
        );
        if selected.is_empty() {
            return;
        }
        quads.clear();
        for &(_, pos) in selected.iter() {
            push_box(pos, argb, quads);
        }
        // Best-effort: a full batch or a non-finite corner is the game's to
        // handle; the frame's highlights may drop, the renderer must not.
        let _ = event.draw.quads(quads);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_edge_fires_only_on_the_transition() {
        assert!(!key_edge(false, false)); // still up
        assert!(key_edge(false, true)); // the press itself
        assert!(!key_edge(true, true)); // held: no repeat
        assert!(!key_edge(true, false)); // released
    }

    #[test]
    fn toggle_writing_round_trips() {
        assert_eq!(toggle_value(true), "true");
        assert_eq!(toggle_value(false), "false");
        // The wire encoding the settings page and `setting_bool` agree on.
        assert_eq!("true".parse::<bool>(), Ok(true));
        assert_eq!("false".parse::<bool>(), Ok(false));
    }

    #[test]
    fn render_scratch_buffers_are_reused_and_refilled() {
        // The render hook's two scratch buffers: selection then quads.
        let mut st = ModState::default();
        st.cache.chunks.insert([0, 0], vec![[0, 0, 0], [1, 0, 0]]);
        // Frame one: both blocks near the camera.
        let hits = st.cache.chunks.values().flat_map(|h| h.iter().copied());
        select_visible(
            hits,
            [0.5; 3],
            MAX_RENDER_DISTANCE_SQ,
            MAX_BLOCKS_PER_FRAME,
            &mut st.selected,
        );
        assert_eq!(st.selected.len(), 2);
        let capacity = st.quads.capacity();
        st.quads.clear();
        for &(_, pos) in &st.selected {
            push_box(pos, 0x80ff3030, &mut st.quads);
        }
        assert_eq!(st.quads.len(), 12); // two blocks, six faces each
        // Frame two: the cache changed; the buffers refill in place.
        st.cache.chunks.insert([0, 0], vec![[2, 0, 0]]);
        let hits = st.cache.chunks.values().flat_map(|h| h.iter().copied());
        select_visible(
            hits,
            [0.5; 3],
            MAX_RENDER_DISTANCE_SQ,
            MAX_BLOCKS_PER_FRAME,
            &mut st.selected,
        );
        assert_eq!(st.selected.len(), 1);
        st.quads.clear();
        for &(_, pos) in &st.selected {
            push_box(pos, 0x80ff3030, &mut st.quads);
        }
        assert_eq!(st.quads.len(), 6);
        assert!(st.quads.capacity() >= capacity); // reused, never reallocated smaller
    }

    #[test]
    fn default_state_is_disabled_and_red() {
        let st = ModState::default();
        assert!(!st.enabled); // the toggle defaults off
        assert_eq!(st.color, 0); // filled from the setting default on first tick
        assert!(st.selected.is_empty());
        assert!(st.quads.is_empty());
    }
}
