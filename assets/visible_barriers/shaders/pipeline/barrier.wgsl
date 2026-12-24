//! Fragment shader for the visible_barriers barrier-block texture.
//!
//! Resolved from `assets/visible_barriers/shaders/pipeline/barrier.wgsl` by
//! the pipeline id `visible_barriers:barrier`. The shader reads the
//! `barrier_pixels` pipeline buffer (256 × vec4<f32>, one RGBA texel per
//! pixel) written by the mod from `src/texture.rs`, and maps texture pixels
//! onto barrier faces with nearest-neighbour UV sampling.

fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    // Map UV (0..1 across the face) to pixel coordinates (0..15) using
    // floor() for nearest-neighbour sampling — no filtering between pixels,
    // so the pixel art stays crisp at any distance.
    let px = i32(floor(input.uv.x * 16.0));
    let py = i32(floor(input.uv.y * 16.0));
    let cx = clamp(px, 0, 15);
    let cy = clamp(py, 0, 15);
    let index = cy * 16 + cx;

    // Read the texel from the pipeline buffer (256 vec4s, one per pixel).
    let texel = barrier_pixels[index];

    // Modulate by the quad's colour so the highlight-color setting tints the
    // texture; alpha is coverage (the texture itself is fully opaque).
    return vec4(texel.rgb * input.color.rgb, input.color.a * texel.a);
}
