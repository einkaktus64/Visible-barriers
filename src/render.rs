//! Pure geometry for the highlight boxes.
//!
//! Each cached target block becomes six axis-aligned quads — the faces of its
//! unit cube — submitted through `WorldDrawContext::quads` with depth testing,
//! so terrain in front hides them and the world's own depth still cuts them.
//! Quads are two-sided and unlit, so winding does not matter.
//!
//! Barrier blocks additionally get a procedural pixel-art texture rendered
//! with `WorldDrawContext::pipeline_quads` and per-face UV coordinates.
//!
//! Every function here writes into a caller-owned scratch buffer: the render
//! path allocates nothing per frame.

use mod_api::{PipelineQuad, WorldDepth, WorldQuad};

use crate::config::{QUAD_ALPHA, QUADS_PER_BLOCK};

/// The six faces of a unit cube as corner offsets in 0/1, in the order
/// top, bottom, +z, -z, +x, -x. Each face's four corners run around its rim;
/// the face lies on the plane where its offset axis is constant.
const FACE_OFFSETS: [[[f64; 3]; 4]; QUADS_PER_BLOCK] = [
    // top (+y)
    [
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
        [1.0, 1.0, 0.0],
    ],
    // bottom (-y)
    [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
    ],
    // front (+z)
    [
        [0.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
        [1.0, 0.0, 1.0],
    ],
    // back (-z)
    [
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0],
    ],
    // right (+x)
    [
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [1.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
    ],
    // left (-x)
    [
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 1.0],
        [0.0, 0.0, 1.0],
    ],
];

/// Pack a 0xRRGGBB highlight color with the highlight alpha into 0xAARRGGBB.
///
/// One face at `QUAD_ALPHA` reads as translucent; the faces that overlap at a
/// block's edges read as solid without any face being fully opaque.
pub fn with_alpha(rgb: u32) -> u32 {
    (QUAD_ALPHA << 24) | (rgb & 0x00ff_ffff)
}

/// Push the six faces of the cube at `pos` into `out`, colored `argb`.
///
/// Each face is one quad of four world-space corners; `out` is the frame's
/// reused scratch buffer, so this function never allocates.
pub fn push_box(pos: [i32; 3], argb: u32, out: &mut Vec<WorldQuad>) {
    let (x, y, z) = (pos[0] as f64, pos[1] as f64, pos[2] as f64);
    for face in FACE_OFFSETS {
        let corners = [
            [x + face[0][0], y + face[0][1], z + face[0][2]],
            [x + face[1][0], y + face[1][1], z + face[1][2]],
            [x + face[2][0], y + face[2][1], z + face[2][2]],
            [x + face[3][0], y + face[3][1], z + face[3][2]],
        ];
        out.push(WorldQuad::new(corners, argb, WorldDepth::Tested));
    }
}

/// Push the six textured faces of the cube at `pos` into `out`, each face
/// spanning the full 0..1 UV range so the pipeline shader maps the barrier
/// pixel art onto it with nearest-neighbour sampling. `argb` tints every face
/// the way `push_box` does, so the user-configured highlight color affects
/// barriers just like the solid-color blocks.
///
/// `out` is the frame's reused scratch buffer, so this function never
/// allocates.
pub fn push_textured_quads(pos: [i32; 3], argb: u32, out: &mut Vec<PipelineQuad>) {
    let (x, y, z) = (pos[0] as f64, pos[1] as f64, pos[2] as f64);
    for face in FACE_OFFSETS {
        let corners = [
            [x + face[0][0], y + face[0][1], z + face[0][2]],
            [x + face[1][0], y + face[1][1], z + face[1][2]],
            [x + face[2][0], y + face[2][1], z + face[2][2]],
            [x + face[3][0], y + face[3][1], z + face[3][2]],
        ];
        out.push(PipelineQuad::spanning(corners, argb));
    }
}

/// Collect the cached hits within `max_dist_sq` of `camera`, nearest first,
/// at most `budget` of them, into `out` as `(distance squared, position,
/// is_barrier)`.
///
/// Distances are measured to the block's center. `out` is the frame's reused
/// scratch buffer: cleared, filled, sorted and truncated in place, never
/// grown past its capacity after warm-up.
pub fn select_visible(
    hits: impl Iterator<Item = ([i32; 3], bool)>,
    camera: [f64; 3],
    max_dist_sq: f64,
    budget: usize,
    out: &mut Vec<(f64, [i32; 3], bool)>,
) {
    out.clear();
    let (cx, cy, cz) = (camera[0], camera[1], camera[2]);
    for (pos, is_barrier) in hits {
        let dx = cx - (pos[0] as f64 + 0.5);
        let dy = cy - (pos[1] as f64 + 0.5);
        let dz = cz - (pos[2] as f64 + 0.5);
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 <= max_dist_sq {
            out.push((d2, pos, is_barrier));
        }
    }
    out.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    out.truncate(budget);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_offsets_are_six_rims_of_four_distinct_corners() {
        assert_eq!(FACE_OFFSETS.len(), QUADS_PER_BLOCK);
        for face in FACE_OFFSETS {
            // Four distinct corners (f64 has no Hash/Eq, so compare pairwise).
            let mut unique = Vec::with_capacity(4);
            for c in face {
                if !unique.contains(&c) {
                    unique.push(c);
                }
            }
            assert_eq!(unique.len(), 4, "face corners must be distinct");
            // All four lie on one plane: one axis is constant across the rim.
            let constant = (0..3).find(|&axis| face.iter().all(|c| c[axis] == face[0][axis]));
            assert!(constant.is_some(), "face must lie on a plane");
            // The plane axis is 0 or 1 (the two ends of that axis).
            let axis = constant.unwrap();
            assert!(face[0][axis] == 0.0 || face[0][axis] == 1.0);
        }
    }

    #[test]
    fn with_alpha_packs_argb() {
        assert_eq!(with_alpha(0xff3030), 0x80ff3030);
        assert_eq!(with_alpha(0x00ff00), 0x8000ff00);
        // An rgb with a stray alpha byte is masked off.
        assert_eq!(with_alpha(0x12345678), 0x80345678);
    }

    #[test]
    fn push_box_writes_six_tested_quads_at_the_block() {
        let mut out = Vec::new();
        push_box([3, 64, -5], 0x80ff3030, &mut out);
        assert_eq!(out.len(), 6);
        for quad in &out {
            assert_eq!(quad.depth, WorldDepth::Tested);
            assert_eq!(quad.color, 0x80ff3030);
            for c in quad.corners {
                assert!(c[0] == 3.0 || c[0] == 4.0, "x must be a cube corner");
                assert!(c[1] == 64.0 || c[1] == 65.0, "y must be a cube corner");
                assert!(c[2] == -5.0 || c[2] == -4.0, "z must be a cube corner");
            }
        }
        // Every axis-aligned face of the cube appears exactly once:
        // six distinct (axis, value) planes.
        let mut planes: Vec<(usize, f64)> = Vec::new();
        for quad in &out {
            let mut seen: Vec<(usize, f64)> = Vec::new();
            for c in quad.corners {
                // The plane axis: the one constant across the quad's corners.
                let axis = (0..3)
                    .find(|&a| quad.corners.iter().all(|k| k[a] == c[a]))
                    .expect("face lies on a plane");
                if !seen.contains(&(axis, c[axis])) {
                    seen.push((axis, c[axis]));
                }
            }
            assert_eq!(seen.len(), 1);
            let plane = seen.into_iter().next().unwrap();
            if !planes.contains(&plane) {
                planes.push(plane);
            }
        }
        assert_eq!(planes.len(), 6, "six distinct faces");
    }

    #[test]
    fn push_textured_quads_writes_six_spanning_quads_at_the_block() {
        let mut out = Vec::new();
        push_textured_quads([3, 64, -5], 0x80ff3030, &mut out);
        assert_eq!(out.len(), 6);
        for quad in &out {
            // UVs span 0..1 on every face.
            assert_eq!(quad.uv, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
            assert_eq!(quad.color, 0x80ff3030);
            for c in quad.corners {
                assert!(c[0] == 3.0 || c[0] == 4.0, "x must be a cube corner");
                assert!(c[1] == 64.0 || c[1] == 65.0, "y must be a cube corner");
                assert!(c[2] == -5.0 || c[2] == -4.0, "z must be a cube corner");
            }
        }
        let mut planes: Vec<(usize, f64)> = Vec::new();
        for quad in &out {
            let mut seen: Vec<(usize, f64)> = Vec::new();
            for c in quad.corners {
                let axis = (0..3)
                    .find(|&a| quad.corners.iter().all(|k| k[a] == c[a]))
                    .expect("face lies on a plane");
                if !seen.contains(&(axis, c[axis])) {
                    seen.push((axis, c[axis]));
                }
            }
            assert_eq!(seen.len(), 1);
            let plane = seen.into_iter().next().unwrap();
            if !planes.contains(&plane) {
                planes.push(plane);
            }
        }
        assert_eq!(planes.len(), 6, "six distinct faces");
    }

    #[test]
    fn select_visible_culls_and_budgets() {
        // Camera at (0.5, 0.5, 0.5): block (0,0,0)'s center is (0.5,0.5,0.5).
        let camera = [0.5, 0.5, 0.5];
        let hits = vec![
            ([10, 0, 0], false), // far: 10.5 - 0.5 = 10 blocks -> d2 = 100
            ([0, 0, 0], true),   // at the camera: d2 = 0
            ([3, 0, 0], false),  // d2 = 9
            ([100, 0, 0], true), // far outside the radius
        ];
        let mut out = Vec::new();
        select_visible(hits.into_iter(), camera, 16.0, 2, &mut out);
        assert_eq!(out.len(), 2); // budget caps at two, nearest first
        assert_eq!(out[0].1, [0, 0, 0]);
        assert!(out[0].2); // barrier
        assert_eq!(out[1].1, [3, 0, 0]);
        assert!(!out[1].2); // not a barrier
        assert!(out[0].0 < out[1].0);
    }

    #[test]
    fn select_visible_empty_and_zero_budget() {
        let mut out = Vec::new();
        select_visible(std::iter::empty(), [0.0; 3], 16.0, 4, &mut out);
        assert!(out.is_empty());
        let hits = vec![([1, 1, 1], true)];
        select_visible(hits.into_iter(), [0.0; 3], 16.0, 0, &mut out);
        assert!(out.is_empty()); // budget zero draws nothing
    }

    #[test]
    fn select_visible_radius_boundary() {
        // Block (4,0,0) center (4.5,0.5,0.5); camera origin: d2 = 4.5^2+0.5^2+0.5^2 = 20.75.
        let hits = vec![([4, 0, 0], true)];
        let mut out = Vec::new();
        select_visible(
            hits.clone().into_iter(),
            [0.0, 0.0, 0.0],
            20.75,
            4,
            &mut out,
        );
        assert_eq!(out.len(), 1); // inclusive boundary
        assert!(out[0].2); // barrier
        select_visible(hits.into_iter(), [0.0, 0.0, 0.0], 20.74, 4, &mut out);
        assert!(out.is_empty());
    }
}
