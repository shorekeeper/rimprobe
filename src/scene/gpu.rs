//! Vulkan objects of the scene: an off screen target with depth, the
//! pipeline that draws into it and the vertex buffers of each frame slot.
//!
//! The scene is not drawn into the interface render pass, which has no depth
//! attachment. It has a render pass of its own with a colour and a depth
//! image, recorded before the interface pass begins. The colour image ends
//! that pass in the shader read only layout and is then sampled by the
//! interface like any other texture.
//!
//! The target is larger than the area it is shown in. Sampling it with a
//! linear filter at half its size averages four texels per pixel, which is
//! the antialiasing of the scene.
//!
//! Geometry that is not opaque is drawn by a second pipeline, after all
//! opaque geometry: it blends by its alpha, is tested against the depth the
//! opaque geometry left and writes no depth itself. Its triangles are not
//! sorted, so where two of them overlap the one drawn later lies on top
//! whichever is nearer. The alpha of the target stays one.
//!
//! Everything here is created through the device of the renderer and has to
//! be destroyed, with the device idle, before the renderer is dropped.

use std::ffi::{c_char, c_void};

use crate::core::{Error, Result};
use crate::render::device::Device;
use crate::render::memory::{as_bytes, DynamicBuffer};
use crate::render::vk::*;

use super::shader;

const COLOR_FORMAT: VkFormat = VK_FORMAT_R8G8B8A8_UNORM;
const DEPTH_FORMAT: VkFormat = VK_FORMAT_D16_UNORM;

/// Size of the push constant block: one 4 x 4 matrix of floats.
const MATRIX_BYTES: u32 = 64;

/// Initial size of a vertex buffer in bytes; buffers grow on demand.
const INITIAL_BUFFER: usize = 64 * 1024;

/// Matrix for geometry that is already stated in normalised device
/// coordinates.
const IDENTITY: [f32; 16] =
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// Vertex of the scene pipeline: a position and a colour in four normalised
/// bytes. Sixteen bytes, with the colour at offset twelve.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SceneVertex {
    pub pos: [f32; 3],
    pub color: [u8; 4],
}

/// Image with its memory and one view of all of it.
struct Attachment {
    image: VkImage,
    memory: VkDeviceMemory,
    view: VkImageView,
}

impl Attachment {
    fn new(
        device: &Device,
        extent: VkExtent2D,
        format: VkFormat,
        usage: VkImageUsageFlags,
        aspect: VkImageAspectFlags,
    ) -> Result<Attachment> {
        let mut attachment =
            Attachment { image: VK_NULL_HANDLE, memory: VK_NULL_HANDLE, view: VK_NULL_HANDLE };
        match attachment.build(device, extent, format, usage, aspect) {
            Ok(()) => Ok(attachment),
            Err(error) => {
                attachment.destroy(device);
                Err(error)
            }
        }
    }

    fn build(
        &mut self,
        device: &Device,
        extent: VkExtent2D,
        format: VkFormat,
        usage: VkImageUsageFlags,
        aspect: VkImageAspectFlags,
    ) -> Result<()> {
        let info = VkImageCreateInfo {
            imageType: VK_IMAGE_TYPE_2D,
            format,
            extent: VkExtent3D { width: extent.width, height: extent.height, depth: 1 },
            mipLevels: 1,
            arrayLayers: 1,
            samples: VK_SAMPLE_COUNT_1_BIT,
            tiling: VK_IMAGE_TILING_OPTIMAL,
            usage,
            sharingMode: VK_SHARING_MODE_EXCLUSIVE,
            initialLayout: VK_IMAGE_LAYOUT_UNDEFINED,
            ..Default::default()
        };
        check("vkCreateImage", unsafe {
            (device.fns.create_image)(device.handle, &info, NO_ALLOCATOR, &mut self.image)
        })?;

        let mut requirements = VkMemoryRequirements::default();
        unsafe {
            (device.fns.get_image_memory_requirements)(device.handle, self.image, &mut requirements);
        }
        let memory_type = device
            .find_memory_type(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT)
            .ok_or_else(|| Error::vulkan("no device local memory type for a scene attachment"))?;
        let allocation = VkMemoryAllocateInfo {
            allocationSize: requirements.size,
            memoryTypeIndex: memory_type,
            ..Default::default()
        };
        check("vkAllocateMemory", unsafe {
            (device.fns.allocate_memory)(device.handle, &allocation, NO_ALLOCATOR, &mut self.memory)
        })?;
        check("vkBindImageMemory", unsafe {
            (device.fns.bind_image_memory)(device.handle, self.image, self.memory, 0)
        })?;

        let view_info = VkImageViewCreateInfo {
            image: self.image,
            viewType: VK_IMAGE_VIEW_TYPE_2D,
            format,
            subresourceRange: VkImageSubresourceRange {
                aspectMask: aspect,
                baseMipLevel: 0,
                levelCount: 1,
                baseArrayLayer: 0,
                layerCount: 1,
            },
            ..Default::default()
        };
        check("vkCreateImageView", unsafe {
            (device.fns.create_image_view)(device.handle, &view_info, NO_ALLOCATOR, &mut self.view)
        })
    }

    /// Destroys whatever was created. Null handles are valid arguments of
    /// every call made here.
    fn destroy(&mut self, device: &Device) {
        unsafe {
            (device.fns.destroy_image_view)(device.handle, self.view, NO_ALLOCATOR);
            (device.fns.destroy_image)(device.handle, self.image, NO_ALLOCATOR);
            (device.fns.free_memory)(device.handle, self.memory, NO_ALLOCATOR);
        }
        (self.view, self.image, self.memory) = (VK_NULL_HANDLE, VK_NULL_HANDLE, VK_NULL_HANDLE);
    }
}

/// Colour and depth images of one size with the framebuffer that joins them.
struct Target {
    color: Attachment,
    depth: Attachment,
    framebuffer: VkFramebuffer,
    extent: VkExtent2D,
}

impl Target {
    fn new(device: &Device, render_pass: VkRenderPass, extent: VkExtent2D) -> Result<Target> {
        let color_usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
        let mut color =
            Attachment::new(device, extent, COLOR_FORMAT, color_usage, VK_IMAGE_ASPECT_COLOR_BIT)?;
        let depth_usage = VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT;
        let mut depth =
            match Attachment::new(device, extent, DEPTH_FORMAT, depth_usage, VK_IMAGE_ASPECT_DEPTH_BIT) {
                Ok(depth) => depth,
                Err(error) => {
                    color.destroy(device);
                    return Err(error);
                }
            };

        let views = [color.view, depth.view];
        let info = VkFramebufferCreateInfo {
            renderPass: render_pass,
            attachmentCount: views.len() as u32,
            pAttachments: views.as_ptr(),
            width: extent.width,
            height: extent.height,
            layers: 1,
            ..Default::default()
        };
        let mut framebuffer: VkFramebuffer = VK_NULL_HANDLE;
        let created = check("vkCreateFramebuffer", unsafe {
            (device.fns.create_framebuffer)(device.handle, &info, NO_ALLOCATOR, &mut framebuffer)
        });
        if let Err(error) = created {
            color.destroy(device);
            depth.destroy(device);
            return Err(error);
        }
        Ok(Target { color, depth, framebuffer, extent })
    }

    fn destroy(&mut self, device: &Device) {
        unsafe {
            (device.fns.destroy_framebuffer)(device.handle, self.framebuffer, NO_ALLOCATOR);
        }
        self.framebuffer = VK_NULL_HANDLE;
        self.color.destroy(device);
        self.depth.destroy(device);
    }
}

/// Vertex buffers of one frame slot. They may be rewritten only after the
/// fence of the slot has signalled.
struct Slot {
    mesh: DynamicBuffer,
    /// Generation of the mesh the buffer holds; nought for none.
    mesh_generation: u64,
    mesh_count: u32,
    /// Leading vertices of the mesh that are opaque; the rest are blended.
    mesh_opaque: u32,
    lines: DynamicBuffer,
    line_count: u32,
    /// Leading vertices of the lines that are opaque.
    line_opaque: u32,
}

pub struct SceneGpu {
    render_pass: VkRenderPass,
    layout: VkPipelineLayout,
    /// Pipeline of opaque geometry, and the one that blends.
    pipeline: VkPipeline,
    blended: VkPipeline,
    target: Option<Target>,
    slots: Vec<Slot>,
}

impl SceneGpu {
    /// Creates the render pass, the pipeline and the buffers of every frame
    /// slot. The target is created by the first `resize`.
    pub fn new(device: &Device, frame_slots: usize) -> Result<SceneGpu> {
        let mut gpu = SceneGpu {
            render_pass: VK_NULL_HANDLE,
            layout: VK_NULL_HANDLE,
            pipeline: VK_NULL_HANDLE,
            blended: VK_NULL_HANDLE,
            target: None,
            slots: Vec::new(),
        };
        match gpu.build(device, frame_slots.max(1)) {
            Ok(()) => Ok(gpu),
            Err(error) => {
                gpu.destroy(device);
                Err(error)
            }
        }
    }

    fn build(&mut self, device: &Device, frame_slots: usize) -> Result<()> {
        self.build_render_pass(device)?;

        let push_range = VkPushConstantRange {
            stageFlags: VK_SHADER_STAGE_VERTEX_BIT,
            offset: 0,
            size: MATRIX_BYTES,
        };
        let layout_info = VkPipelineLayoutCreateInfo {
            pushConstantRangeCount: 1,
            pPushConstantRanges: &push_range,
            ..Default::default()
        };
        check("vkCreatePipelineLayout", unsafe {
            (device.fns.create_pipeline_layout)(device.handle, &layout_info, NO_ALLOCATOR, &mut self.layout)
        })?;

        // The modules are only needed while the pipeline is being created.
        let vertex = shader_module(device, &shader::vertex())?;
        let fragment = match shader_module(device, &shader::fragment()) {
            Ok(module) => module,
            Err(error) => {
                unsafe { (device.fns.destroy_shader_module)(device.handle, vertex, NO_ALLOCATOR) };
                return Err(error);
            }
        };
        let built = self.build_pipelines(device, vertex, fragment);
        unsafe {
            (device.fns.destroy_shader_module)(device.handle, vertex, NO_ALLOCATOR);
            (device.fns.destroy_shader_module)(device.handle, fragment, NO_ALLOCATOR);
        }
        built?;

        for _ in 0..frame_slots {
            let mesh = DynamicBuffer::new(device, INITIAL_BUFFER, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT)?;
            let lines = match DynamicBuffer::new(device, INITIAL_BUFFER, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT) {
                Ok(lines) => lines,
                Err(error) => {
                    let mut mesh = mesh;
                    mesh.destroy(device);
                    return Err(error);
                }
            };
            let (mesh_count, mesh_opaque, line_count, line_opaque) = (0, 0, 0, 0);
            self.slots.push(Slot { mesh, mesh_generation: 0, mesh_count, mesh_opaque, lines, line_count, line_opaque });
        }
        Ok(())
    }

    /// One subpass with a colour and a depth attachment, both cleared on
    /// load. The colour image is left ready to be sampled.
    ///
    /// The first dependency holds the pass until the fragment stage of an
    /// earlier frame has finished sampling the colour image. The second holds
    /// later sampling until the colour writes of this pass are done.
    fn build_render_pass(&mut self, device: &Device) -> Result<()> {
        let attachments = [
            VkAttachmentDescription {
                format: COLOR_FORMAT,
                samples: VK_SAMPLE_COUNT_1_BIT,
                loadOp: VK_ATTACHMENT_LOAD_OP_CLEAR,
                storeOp: VK_ATTACHMENT_STORE_OP_STORE,
                stencilLoadOp: VK_ATTACHMENT_LOAD_OP_DONT_CARE,
                stencilStoreOp: VK_ATTACHMENT_STORE_OP_DONT_CARE,
                initialLayout: VK_IMAGE_LAYOUT_UNDEFINED,
                finalLayout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                ..Default::default()
            },
            VkAttachmentDescription {
                format: DEPTH_FORMAT,
                samples: VK_SAMPLE_COUNT_1_BIT,
                loadOp: VK_ATTACHMENT_LOAD_OP_CLEAR,
                storeOp: VK_ATTACHMENT_STORE_OP_DONT_CARE,
                stencilLoadOp: VK_ATTACHMENT_LOAD_OP_DONT_CARE,
                stencilStoreOp: VK_ATTACHMENT_STORE_OP_DONT_CARE,
                initialLayout: VK_IMAGE_LAYOUT_UNDEFINED,
                finalLayout: VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                ..Default::default()
            },
        ];
        let color_ref =
            VkAttachmentReference { attachment: 0, layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL };
        let depth_ref = VkAttachmentReference {
            attachment: 1,
            layout: VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
        };
        let subpass = VkSubpassDescription {
            pipelineBindPoint: VK_PIPELINE_BIND_POINT_GRAPHICS,
            colorAttachmentCount: 1,
            pColorAttachments: &color_ref,
            pDepthStencilAttachment: &depth_ref,
            ..Default::default()
        };

        let depth_tests =
            VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT;
        let dependencies = [
            VkSubpassDependency {
                srcSubpass: VK_SUBPASS_EXTERNAL,
                dstSubpass: 0,
                srcStageMask: VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | depth_tests,
                dstStageMask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | depth_tests,
                srcAccessMask: VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
                dstAccessMask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                    | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT
                    | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
                dependencyFlags: 0,
            },
            VkSubpassDependency {
                srcSubpass: 0,
                dstSubpass: VK_SUBPASS_EXTERNAL,
                srcStageMask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                dstStageMask: VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                srcAccessMask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                dstAccessMask: VK_ACCESS_SHADER_READ_BIT,
                dependencyFlags: 0,
            },
        ];
        let info = VkRenderPassCreateInfo {
            attachmentCount: attachments.len() as u32,
            pAttachments: attachments.as_ptr(),
            subpassCount: 1,
            pSubpasses: &subpass,
            dependencyCount: dependencies.len() as u32,
            pDependencies: dependencies.as_ptr(),
            ..Default::default()
        };
        check("vkCreateRenderPass", unsafe {
            (device.fns.create_render_pass)(device.handle, &info, NO_ALLOCATOR, &mut self.render_pass)
        })
    }

    /// Creates the opaque and the blended pipeline. A handle is stored as
    /// soon as it exists, so `destroy` reaches it when the other fails.
    fn build_pipelines(&mut self, device: &Device, vertex: VkShaderModule, fragment: VkShaderModule) -> Result<()> {
        self.pipeline = self.pipeline_for(device, vertex, fragment, false)?;
        self.blended = self.pipeline_for(device, vertex, fragment, true)?;
        Ok(())
    }

    /// Triangle list pipeline with depth test and no culling, so both faces
    /// of a surface are drawn. Without `blended` it writes depth and
    /// replaces the colour. With it the colour is mixed in by its alpha and
    /// no depth is written; the alpha of the target is left as it is,
    /// because the target is later composited by that alpha.
    fn pipeline_for(
        &self,
        device: &Device,
        vertex: VkShaderModule,
        fragment: VkShaderModule,
        blended: bool,
    ) -> Result<VkPipeline> {
        let entry = b"main\0".as_ptr() as *const c_char;
        let stages = [
            VkPipelineShaderStageCreateInfo {
                stage: VK_SHADER_STAGE_VERTEX_BIT,
                module: vertex,
                pName: entry,
                ..Default::default()
            },
            VkPipelineShaderStageCreateInfo {
                stage: VK_SHADER_STAGE_FRAGMENT_BIT,
                module: fragment,
                pName: entry,
                ..Default::default()
            },
        ];

        let binding = VkVertexInputBindingDescription {
            binding: 0,
            stride: std::mem::size_of::<SceneVertex>() as u32,
            inputRate: VK_VERTEX_INPUT_RATE_VERTEX,
        };
        let attributes = [
            VkVertexInputAttributeDescription {
                location: 0,
                binding: 0,
                format: VK_FORMAT_R32G32B32_SFLOAT,
                offset: 0,
            },
            VkVertexInputAttributeDescription {
                location: 1,
                binding: 0,
                format: VK_FORMAT_R8G8B8A8_UNORM,
                offset: 12,
            },
        ];
        let vertex_input = VkPipelineVertexInputStateCreateInfo {
            vertexBindingDescriptionCount: 1,
            pVertexBindingDescriptions: &binding,
            vertexAttributeDescriptionCount: attributes.len() as u32,
            pVertexAttributeDescriptions: attributes.as_ptr(),
            ..Default::default()
        };
        let assembly = VkPipelineInputAssemblyStateCreateInfo {
            topology: VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST,
            ..Default::default()
        };
        let viewport =
            VkPipelineViewportStateCreateInfo { viewportCount: 1, scissorCount: 1, ..Default::default() };
        let raster = VkPipelineRasterizationStateCreateInfo {
            polygonMode: VK_POLYGON_MODE_FILL,
            cullMode: VK_CULL_MODE_NONE,
            frontFace: VK_FRONT_FACE_COUNTER_CLOCKWISE,
            lineWidth: 1.0,
            ..Default::default()
        };
        let multisample = VkPipelineMultisampleStateCreateInfo {
            rasterizationSamples: VK_SAMPLE_COUNT_1_BIT,
            ..Default::default()
        };
        let depth = VkPipelineDepthStencilStateCreateInfo {
            depthTestEnable: VK_TRUE,
            depthWriteEnable: if blended { VK_FALSE } else { VK_TRUE },
            depthCompareOp: VK_COMPARE_OP_LESS_OR_EQUAL,
            maxDepthBounds: 1.0,
            ..Default::default()
        };
        let blend_attachment = if blended {
            VkPipelineColorBlendAttachmentState {
                blendEnable: VK_TRUE,
                srcColorBlendFactor: VK_BLEND_FACTOR_SRC_ALPHA,
                dstColorBlendFactor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
                colorBlendOp: VK_BLEND_OP_ADD,
                srcAlphaBlendFactor: VK_BLEND_FACTOR_ZERO,
                dstAlphaBlendFactor: VK_BLEND_FACTOR_ONE,
                alphaBlendOp: VK_BLEND_OP_ADD,
                colorWriteMask: VK_COLOR_COMPONENT_RGBA,
            }
        } else {
            VkPipelineColorBlendAttachmentState { colorWriteMask: VK_COLOR_COMPONENT_RGBA, ..Default::default() }
        };
        let blend = VkPipelineColorBlendStateCreateInfo {
            attachmentCount: 1,
            pAttachments: &blend_attachment,
            ..Default::default()
        };
        let dynamic_states = [VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR];
        let dynamic = VkPipelineDynamicStateCreateInfo {
            dynamicStateCount: dynamic_states.len() as u32,
            pDynamicStates: dynamic_states.as_ptr(),
            ..Default::default()
        };

        let info = VkGraphicsPipelineCreateInfo {
            stageCount: stages.len() as u32,
            pStages: stages.as_ptr(),
            pVertexInputState: &vertex_input,
            pInputAssemblyState: &assembly,
            pViewportState: &viewport,
            pRasterizationState: &raster,
            pMultisampleState: &multisample,
            pDepthStencilState: &depth as *const _ as *const c_void,
            pColorBlendState: &blend,
            pDynamicState: &dynamic,
            layout: self.layout,
            renderPass: self.render_pass,
            subpass: 0,
            basePipelineIndex: -1,
            ..Default::default()
        };
        let mut pipeline: VkPipeline = VK_NULL_HANDLE;
        check("vkCreateGraphicsPipelines", unsafe {
            (device.fns.create_graphics_pipelines)(
                device.handle,
                VK_NULL_HANDLE,
                1,
                &info,
                NO_ALLOCATOR,
                &mut pipeline,
            )
        })?;
        Ok(pipeline)
    }

    /// Size of the target in texels, when there is one.
    pub fn extent(&self) -> Option<VkExtent2D> {
        self.target.as_ref().map(|target| target.extent)
    }

    /// Replaces the target with one of another size and returns the view of
    /// its colour image.
    ///
    /// The old target is destroyed first, so the caller waits for the device
    /// to be idle before the call. On failure there is no target.
    pub fn resize(&mut self, device: &Device, extent: VkExtent2D) -> Result<VkImageView> {
        if let Some(mut old) = self.target.take() {
            old.destroy(device);
        }
        let target = Target::new(device, self.render_pass, extent)?;
        let view = target.color.view;
        self.target = Some(target);
        Ok(view)
    }

    /// Writes the geometry of a frame into the buffers of its slot.
    ///
    /// The mesh is written only when the slot holds another generation of it;
    /// the lines depend on the camera and are written every time. Each comes
    /// with the number of its leading vertices that are opaque; the vertices
    /// behind them are drawn blended.
    pub fn upload(
        &mut self,
        device: &Device,
        slot: usize,
        mesh: (&[SceneVertex], usize),
        generation: u64,
        lines: (&[SceneVertex], usize),
    ) -> Result<()> {
        let Some(frame) = self.slots.get_mut(slot) else { return Ok(()) };
        let ((mesh, mesh_opaque), (lines, line_opaque)) = (mesh, lines);
        if frame.mesh_generation != generation {
            let bytes = as_bytes(mesh);
            frame.mesh.reserve(device, bytes.len())?;
            frame.mesh.write(bytes);
            frame.mesh.buffer.flush(device)?;
            (frame.mesh_generation, frame.mesh_count) = (generation, mesh.len() as u32);
            frame.mesh_opaque = mesh_opaque.min(mesh.len()) as u32;
        }
        let bytes = as_bytes(lines);
        frame.lines.reserve(device, bytes.len())?;
        frame.lines.write(bytes);
        frame.lines.buffer.flush(device)?;
        frame.line_count = lines.len() as u32;
        frame.line_opaque = line_opaque.min(lines.len()) as u32;
        Ok(())
    }

    /// Records the scene pass: the mesh through `matrix`, then the lines,
    /// which are already in normalised device coordinates; first the opaque
    /// part of both, then the blended part of both.
    ///
    /// The command buffer is recording with no render pass active, and is
    /// left that way. `clear` is the background colour.
    pub unsafe fn record(
        &self,
        device: &Device,
        command_buffer: VkCommandBuffer,
        slot: usize,
        matrix: &[f32; 16],
        clear: [f32; 4],
    ) {
        let (Some(target), Some(frame)) = (&self.target, self.slots.get(slot)) else { return };

        // The second clear value is read as a depth of one: the depth member
        // of the union overlays the first float.
        let clears = [VkClearValue { color: clear }, VkClearValue { color: [1.0, 0.0, 0.0, 0.0] }];
        let area = VkRect2D { offset: VkOffset2D { x: 0, y: 0 }, extent: target.extent };
        let begin = VkRenderPassBeginInfo {
            renderPass: self.render_pass,
            framebuffer: target.framebuffer,
            renderArea: area,
            clearValueCount: clears.len() as u32,
            pClearValues: clears.as_ptr(),
            ..Default::default()
        };
        (device.fns.cmd_begin_render_pass)(command_buffer, &begin, VK_SUBPASS_CONTENTS_INLINE);

        let viewport = VkViewport {
            x: 0.0,
            y: 0.0,
            width: target.extent.width as f32,
            height: target.extent.height as f32,
            minDepth: 0.0,
            maxDepth: 1.0,
        };
        (device.fns.cmd_set_viewport)(command_buffer, 0, 1, &viewport);
        (device.fns.cmd_set_scissor)(command_buffer, 0, 1, &area);

        let offsets: [VkDeviceSize; 1] = [0];
        // Both pipelines share the layout and the dynamic state, so the
        // viewport and the scissor set above hold for every draw.
        let (mesh, lines) = (frame.mesh.buffer.handle, frame.lines.buffer.handle);
        let sheer_mesh = frame.mesh_count.saturating_sub(frame.mesh_opaque);
        let sheer_lines = frame.line_count.saturating_sub(frame.line_opaque);
        let draws = [
            (self.pipeline, mesh, 0, frame.mesh_opaque, matrix),
            (self.pipeline, lines, 0, frame.line_opaque, &IDENTITY),
            (self.blended, mesh, frame.mesh_opaque, sheer_mesh, matrix),
            (self.blended, lines, frame.line_opaque, sheer_lines, &IDENTITY),
        ];
        for (pipeline, buffer, first, count, transform) in draws {
            if count == 0 {
                continue;
            }
            (device.fns.cmd_bind_pipeline)(command_buffer, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
            (device.fns.cmd_push_constants)(
                command_buffer,
                self.layout,
                VK_SHADER_STAGE_VERTEX_BIT,
                0,
                MATRIX_BYTES,
                transform.as_ptr() as *const c_void,
            );
            (device.fns.cmd_bind_vertex_buffers)(command_buffer, 0, 1, &buffer, offsets.as_ptr());
            (device.fns.cmd_draw)(command_buffer, count, 1, first, 0);
        }
        (device.fns.cmd_end_render_pass)(command_buffer);
    }

    /// Destroys every object. The caller has waited for the device to be
    /// idle. Safe to call on a partly built instance.
    pub fn destroy(&mut self, device: &Device) {
        if let Some(mut target) = self.target.take() {
            target.destroy(device);
        }
        for slot in &mut self.slots {
            slot.mesh.destroy(device);
            slot.lines.destroy(device);
        }
        self.slots.clear();
        unsafe {
            (device.fns.destroy_pipeline)(device.handle, self.pipeline, NO_ALLOCATOR);
            (device.fns.destroy_pipeline)(device.handle, self.blended, NO_ALLOCATOR);
            (device.fns.destroy_pipeline_layout)(device.handle, self.layout, NO_ALLOCATOR);
            (device.fns.destroy_render_pass)(device.handle, self.render_pass, NO_ALLOCATOR);
        }
        (self.pipeline, self.layout, self.render_pass) = (VK_NULL_HANDLE, VK_NULL_HANDLE, VK_NULL_HANDLE);
        self.blended = VK_NULL_HANDLE;
    }
}

fn shader_module(device: &Device, words: &[u32]) -> Result<VkShaderModule> {
    let info = VkShaderModuleCreateInfo {
        codeSize: std::mem::size_of_val(words),
        pCode: words.as_ptr(),
        ..Default::default()
    };
    let mut module: VkShaderModule = VK_NULL_HANDLE;
    check("vkCreateShaderModule", unsafe {
        (device.fns.create_shader_module)(device.handle, &info, NO_ALLOCATOR, &mut module)
    })?;
    Ok(module)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vertex_matches_the_pipeline_layout() {
        assert_eq!(std::mem::size_of::<SceneVertex>(), 16);
        assert_eq!(std::mem::offset_of!(SceneVertex, color), 12);
    }
}