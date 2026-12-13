//! Scene layer: application drawn Vulkan content between the interface layers.
//!
//! A frame is recorded in a fixed order: queued texture copies, the layer
//! prepass, then one render pass holding the base interface geometry, the
//! layer draw and the top interface geometry. Popup lists and the diagnostic
//! overlay therefore stay above whatever the layer draws, and the layer stays
//! above panel backgrounds.
//!
//! The layer and every Vulkan object it creates belong to the application. The
//! renderer keeps no reference between frames; it is handed the layer for the
//! duration of one `Renderer::render` call.
//!
//! Per frame data is kept once per frame slot. A slot may be rewritten only
//! after its fence has signalled, and that wait happens inside the renderer,
//! which is why uploading is a phase of the frame rather than a step before it.

use crate::core::Result;
use crate::render::device::Device;
use crate::render::vk::{VkCommandBuffer, VkExtent2D};

pub trait SceneLayer {
    /// Writes the data of this frame into the buffers of one slot.
    ///
    /// Called after the fence of the slot has signalled and before anything is
    /// recorded, so no buffer the device still reads is overwritten. An error
    /// abandons the frame.
    fn upload(&mut self, device: &Device, slot: usize) -> Result<()>;

    /// Records work that cannot run inside a render pass: compute dispatches,
    /// buffer fills, transfers and the barriers between them.
    ///
    /// The caller passes a command buffer that is recording with no render
    /// pass active, after the queued texture copies. The implementation leaves
    /// it in that state.
    unsafe fn prepass(&self, device: &Device, command_buffer: VkCommandBuffer, slot: usize);

    /// Records draw commands inside the interface render pass.
    ///
    /// The pass has one subpass with one colour attachment and no depth
    /// attachment; `extent` is its size in pixels. On entry the viewport covers
    /// the whole surface. The scissor, the bound pipeline, descriptor sets and
    /// vertex buffers are whatever the interface left behind and have to be set
    /// before the first draw. Nothing needs restoring afterwards: the top
    /// interface layer binds its complete state again.
    unsafe fn draw(
        &self,
        device: &Device,
        command_buffer: VkCommandBuffer,
        slot: usize,
        extent: VkExtent2D,
    );
}