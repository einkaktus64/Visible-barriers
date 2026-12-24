//! Render pipeline registration for the barrier-block texture.
//!
//! Builds the `RenderPipeline` that the `register_render_pipelines` hook
//! pushes into `event.pipelines`. The pipeline reads the `barrier_pixels`
//! pipeline buffer (procedural pixel art from `src/texture.rs`) and draws it
//! onto barrier faces via `WorldDrawContext::pipeline_quads`. The pipeline is
//! optional: if the shader or the GPU can't build it, the game keeps running
//! and barrier blocks fall back to solid-color boxes.

use mod_api::{
    ClientHost, Identifier, PipelineBlend, RenderPipeline, RenderPipelineRef, WorldDepth,
};

use crate::texture::{PIPELINE_FRAGMENT, PIPELINE_ID, TEXTURE_BUFFER_BYTES, TEXTURE_BUFFER_NAME};

/// Resolve the barrier-texture pipeline handle from the host's render assets.
/// Returns `None` if the pipeline can't be built (missing shader, GPU refusal).
pub fn resolve_pipeline(host: &dyn ClientHost) -> Option<RenderPipelineRef> {
    host.render_assets()
        .render_pipeline(&Identifier::parse(PIPELINE_ID).unwrap())
        .ok()
}

/// Build the barrier-texture pipeline and push it onto the registration
/// event. Called from `Hooks::register_render_pipelines`.
pub fn register_pipeline(event: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
    event.pipelines.push(
        RenderPipeline::new(
            Identifier::parse(PIPELINE_ID).unwrap(),
            Identifier::parse(PIPELINE_FRAGMENT).unwrap(),
            PipelineBlend::Translucent,
            WorldDepth::Tested,
        )
        .reads_buffer(TEXTURE_BUFFER_NAME, TEXTURE_BUFFER_BYTES as u32)
        .optional(),
    );
}
