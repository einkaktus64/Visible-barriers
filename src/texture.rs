//! Procedural 16×16 pixel-art texture for barrier blocks.
//!
//! The texture is generated entirely in Rust as a palette-indexed bitmap and
//! uploaded to the render pipeline once per frame (the buffer retains its
//! contents across frames, so the write is cheap). A WGSL fragment shader
//! maps texture pixels onto barrier faces using nearest-neighbour UV sampling
//! — no external PNG or GPU resource is ever created.
//!
//! Palette (all colours are 0xRRGGBB, written as [r, g, b, a] with each
//! component in 0.0..=1.0 for the pipeline buffer):
//!   0 = #080808  nearly black — the centre
//!   1 = #FF2020  bright red — the thick outer border and the diagonal stripe
//!   2 = #990000  dark crimson — depth shading inside the border
//!   3 = #FF5555  highlight red — bright accent near the border

/// The four palette colours as [r, g, b, a] in 0.0..=1.0.
const PALETTE: [[f32; 4]; 4] = [
    [0.031, 0.031, 0.031, 1.0], // #080808 — nearly black centre
    [1.000, 0.125, 0.125, 1.0], // #FF2020 — bright red border + stripe
    [0.600, 0.000, 0.000, 1.0], // #990000 — dark crimson shading
    [1.000, 0.333, 0.333, 1.0], // #FF5555 — bright red highlight
];

/// Palette indices used in the bitmap.
const BG: usize = 0; // nearly black centre
const BORDER: usize = 1; // bright red outer border + diagonal stripe
const SHADE: usize = 2; // dark crimson shading
const HIGHLIGHT: usize = 3; // bright red highlight

/// Returns the palette index for pixel `(x, y)` in the 16×16 texture.
///
/// Design:
///   - A two-pixel-thick bright-red border frames the texture.
///   - Dark crimson shading sits just inside the border for depth.
///   - Bright red highlights catch the top-left inside corners.
///   - The 8×8 centre is nearly black.
///   - A diagonal bright-red warning stripe runs from the upper-left to the
///     lower-right through the centre.
const fn pixel_at(x: usize, y: usize) -> usize {
    // Border (two pixels thick on all sides).
    if x < 2 || x >= 14 || y < 2 || y >= 14 {
        return BORDER;
    }
    // Diagonal warning stripe from upper-left to lower-right through centre.
    if x >= 4 && x <= 11 && y >= 4 && y <= 11 && x == y {
        return BORDER;
    }
    // Centre is nearly black.
    if x >= 4 && x <= 11 && y >= 4 && y <= 11 {
        return BG;
    }
    // Highlights at the inside corners (top-left and bottom-right).
    if (x == 3 || x == 12) && (y == 3 || y == 13) {
        return HIGHLIGHT;
    }
    // Shading just inside the border.
    SHADE
}

/// Build the 16×16 pixel array at compile time.
const fn build_barrier_pixels() -> [[f32; 4]; 256] {
    let mut pixels = [PALETTE[BG]; 256];
    let mut y = 0usize;
    while y < 16 {
        let mut x = 0usize;
        while x < 16 {
            pixels[y * 16 + x] = PALETTE[pixel_at(x, y)];
            x += 1;
        }
        y += 1;
    }
    pixels
}

/// The 16×16 barrier pixel-art texture, row-major (y * 16 + x).
pub const BARRIER_PIXELS: [[f32; 4]; 256] = build_barrier_pixels();

/// Convert the `[[f32; 4]; 256]` pixel array into a flat `[u8; 4096]` byte
/// slice suitable for `WorldDrawContext::write_pipeline_buffer`. Each pixel
/// occupies 16 bytes (4 × f32 LE) in row-major order.
pub const BARRIER_PIXEL_BYTES: [u8; 4096] = pixels_to_bytes(BARRIER_PIXELS);

/// Const-fn conversion of `[[f32; 4]; 256]` to `[u8; 4096]`.
const fn pixels_to_bytes(pixels: [[f32; 4]; 256]) -> [u8; 4096] {
    let mut bytes = [0u8; 4096];
    let mut i = 0usize;
    while i < 256 {
        let mut j = 0usize;
        while j < 4 {
            let b = pixels[i][j].to_le_bytes();
            let mut k = 0usize;
            while k < 4 {
                bytes[i * 16 + j * 4 + k] = b[k];
                k += 1;
            }
            j += 1;
        }
        i += 1;
    }
    bytes
}

/// Name of the pipeline buffer the shader reads as `array<vec4<f32>, 256>`.
pub const TEXTURE_BUFFER_NAME: &str = "barrier_pixels";

/// Total byte size of the texture buffer (256 pixels × 16 bytes).
pub const TEXTURE_BUFFER_BYTES: usize = 4096;

/// The pipeline id: `visible_barriers:barrier`.
pub const PIPELINE_ID: &str = "visible_barriers:barrier";

/// The fragment shader id, resolving to
/// `assets/visible_barriers/shaders/pipeline/barrier.wgsl`.
pub const PIPELINE_FRAGMENT: &str = "visible_barriers:barrier";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_array_has_256_entries() {
        assert_eq!(BARRIER_PIXELS.len(), 256);
    }

    #[test]
    fn byte_buffer_matches_pixel_array() {
        let mut expected = [0u8; 4096];
        let mut i = 0usize;
        while i < 256 {
            let mut j = 0usize;
            while j < 4 {
                let b = BARRIER_PIXELS[i][j].to_le_bytes();
                let mut k = 0usize;
                while k < 4 {
                    expected[i * 16 + j * 4 + k] = b[k];
                    k += 1;
                }
                j += 1;
            }
            i += 1;
        }
        assert_eq!(BARRIER_PIXEL_BYTES, expected);
    }

    #[test]
    fn border_pixels_are_bright_red() {
        assert_eq!(BARRIER_PIXELS[0], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[255], PALETTE[BORDER]);
    }

    #[test]
    fn centre_pixel_is_nearly_black() {
        // (7, 8) and (8, 7) are at the centre, off the diagonal — nearly black.
        assert_eq!(BARRIER_PIXELS[7 * 16 + 8], PALETTE[BG]);
        assert_eq!(BARRIER_PIXELS[8 * 16 + 7], PALETTE[BG]);
    }

    #[test]
    fn diagonal_stripe_is_bright_red() {
        // The diagonal stripe passes through (4, 4) to (11, 11).
        assert_eq!(BARRIER_PIXELS[4 * 16 + 4], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[7 * 16 + 7], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[11 * 16 + 11], PALETTE[BORDER]);
    }

    #[test]
    fn shading_just_inside_border() {
        // (2, 2) is just inside the top-left border corner — shaded.
        assert_eq!(BARRIER_PIXELS[2 * 16 + 2], PALETTE[SHADE]);
        // (13, 13) is just inside the bottom-right border corner — shaded.
        assert_eq!(BARRIER_PIXELS[13 * 16 + 13], PALETTE[SHADE]);
    }

    #[test]
    fn highlight_at_inside_corners() {
        // (3, 3) and (12, 13) are highlight pixels.
        assert_eq!(BARRIER_PIXELS[3 * 16 + 3], PALETTE[HIGHLIGHT]);
        assert_eq!(BARRIER_PIXELS[13 * 16 + 12], PALETTE[HIGHLIGHT]);
    }
}
