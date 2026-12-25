//! Procedural 16×16 pixel-art texture for barrier blocks.
//!
//! The texture is generated entirely in Rust as a palette-indexed bitmap and
//! uploaded to the render pipeline once per frame (the buffer retains its
//! contents across frames, so the write is cheap). A WGSL fragment shader
//! maps texture pixels onto barrier faces using nearest-neighbour UV sampling
//! — no external PNG or GPU resource is ever created.
//!
//! Design: classic Minecraft barrier — a thick symmetric X inside a bold
//! border, screaming "DO NOT PASS". A dark translucent centre lets the world
//! show through slightly so the box still reads as a volume; a saturated
//! red X pops with maximum contrast. Shade on the inner border and a hot
//! highlight at the intersection add depth without muddying the icon.
//!
//! Palette (each component in 0.0..=1.0, written as [r, g, b, a]):
//!   0 = #1A0404 void red   — dark translucent centre
//!   1 = #F21A1A barrier red — border + the big X
//!   2 = #730C0C shade red   — depth shading inside the border
//!   3 = #FF8C99 crimson     — hot highlight at the X intersection

/// The four palette colours as [r, g, b, a] in 0.0..=1.0.
const PALETTE: [[f32; 4]; 4] = [
    [0.100, 0.020, 0.020, 0.550], // #1A0404 — void red centre
    [0.950, 0.100, 0.100, 0.900], // #F21A1A — barrier red border + X
    [0.450, 0.050, 0.050, 0.800], // #730C0C — shade red depth
    [1.000, 0.550, 0.600, 0.950], // #FF8C99 — crimson highlight
];

/// Palette indices used in the bitmap.
const BG: usize = 0; // void red — translucent dark centre
const BORDER: usize = 1; // barrier red — outer border + diagonal X
const SHADE: usize = 2; // shade red — inner border shading
const HIGHLIGHT: usize = 3; // crimson — hot centre highlight

/// Returns the palette index for pixel `(x, y)` in the 16×16 texture.
///
/// Design:
///   - Two-pixel-thick red border frames the texture.
///   - Dark red shading sits just inside the border.
///   - A thick symmetric X (barrier red) runs corner-to-corner through centre.
///   - A crimson highlight marks the X intersection at centre.
///   - The centre (off the X arms) is void red.
const fn pixel_at(x: usize, y: usize) -> usize {
    // Border (two pixels thick on all sides).
    if x < 2 || x >= 14 || y < 2 || y >= 14 {
        return BORDER;
    }
    // Inner border shading just inside the outer border.
    if x == 2 || x == 13 || y == 2 || y == 13 {
        return SHADE;
    }
    // Hot crimson highlight at the exact centre intersection of the X.
    if (x == 7 || x == 8) && (y == 7 || y == 8) {
        return HIGHLIGHT;
    }
    // Thick symmetric X: main diagonal (x == y) and anti-diagonal (x + y == 15),
    // but keep arms inside the shaded ring (x,y in 3..12).
    let x_in = x >= 3 && x <= 12;
    let y_in = y >= 3 && y <= 12;
    if x_in && y_in && (x == y || x + y == 15) {
        return BORDER;
    }
    // Centre is void red.
    BG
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
    fn border_pixels_are_barrier_red() {
        assert_eq!(BARRIER_PIXELS[0], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[255], PALETTE[BORDER]);
    }

    #[test]
    fn centre_pixel_is_highlight() {
        // The X intersection at (7,7), (7,8), (8,7), (8,8) is crimson highlight.
        assert_eq!(BARRIER_PIXELS[7 * 16 + 7], PALETTE[HIGHLIGHT]);
        assert_eq!(BARRIER_PIXELS[7 * 16 + 8], PALETTE[HIGHLIGHT]);
        assert_eq!(BARRIER_PIXELS[8 * 16 + 7], PALETTE[HIGHLIGHT]);
        assert_eq!(BARRIER_PIXELS[8 * 16 + 8], PALETTE[HIGHLIGHT]);
    }

    #[test]
    fn x_arms_are_barrier_red() {
        // Main diagonal inside the shaded ring.
        assert_eq!(BARRIER_PIXELS[4 * 16 + 4], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[5 * 16 + 5], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[10 * 16 + 10], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[11 * 16 + 11], PALETTE[BORDER]);
        // Anti-diagonal inside the shaded ring.
        assert_eq!(BARRIER_PIXELS[4 * 16 + 11], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[5 * 16 + 10], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[10 * 16 + 5], PALETTE[BORDER]);
        assert_eq!(BARRIER_PIXELS[11 * 16 + 4], PALETTE[BORDER]);
    }

    #[test]
    fn centre_off_x_is_void_red() {
        // (4, 5) is centre but not on an X arm — void red.
        assert_eq!(BARRIER_PIXELS[4 * 16 + 5], PALETTE[BG]);
        // (5, 4) likewise.
        assert_eq!(BARRIER_PIXELS[5 * 16 + 4], PALETTE[BG]);
        // (10, 11) likewise.
        assert_eq!(BARRIER_PIXELS[10 * 16 + 11], PALETTE[BG]);
        // (11, 10) likewise.
        assert_eq!(BARRIER_PIXELS[11 * 16 + 10], PALETTE[BG]);
    }

    #[test]
    fn shading_just_inside_border() {
        // (2, 2) is just inside the top-left border corner — shaded.
        assert_eq!(BARRIER_PIXELS[2 * 16 + 2], PALETTE[SHADE]);
        // (13, 13) is just inside the bottom-right border corner — shaded.
        assert_eq!(BARRIER_PIXELS[13 * 16 + 13], PALETTE[SHADE]);
        // (2, 13) top-left... no, bottom-left inner corner.
        assert_eq!(BARRIER_PIXELS[13 * 16 + 2], PALETTE[SHADE]);
        // (2, 13) top-right inner corner.
        assert_eq!(BARRIER_PIXELS[2 * 16 + 13], PALETTE[SHADE]);
    }
}
