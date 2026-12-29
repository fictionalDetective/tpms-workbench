// SPDX-License-Identifier: Apache-2.0

//! wgpu raymarched implicit preview (P1-26, guide section 22).
//!
//! The preview is a single egui-wgpu paint callback: one pipeline, one 64-byte
//! uniform buffer and a fullscreen triangle. Slider and camera changes rewrite the
//! uniform in `prepare`; the shader and pipeline are created once and shared by the
//! callback resources attached to eframe's renderer.

mod params;

use std::borrow::Cow;
use std::fmt;

use eframe::egui;
use eframe::egui_wgpu::{
    Callback, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor, wgpu,
};
use wgpu::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, BufferBinding, BufferBindingType, BufferDescriptor, BufferUsages,
    ColorTargetState, ColorWrites, FragmentState, MultisampleState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, PrimitiveState, RenderPass, RenderPipelineDescriptor,
    ShaderModuleDescriptor, ShaderSource, ShaderStages, VertexState,
};

pub use params::{MAX_STEPS, PreviewCamera, PreviewParams, PreviewPreset, UNIFORM_BYTES};

/// Shader source compiled into the preview pipeline.
const SHADER: &str = include_str!("shader.wgsl");

/// Why the preview pipeline could not be installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewInitError {
    message: String,
}

impl PreviewInitError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Human-readable validation error from wgpu.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for PreviewInitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PreviewInitError {}

/// GPU resources stored in egui-wgpu's callback resources.
struct PreviewResources {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform: wgpu::Buffer,
}

impl fmt::Debug for PreviewResources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewResources")
            .field("uniform_bytes", &UNIFORM_BYTES)
            .finish_non_exhaustive()
    }
}

impl PreviewResources {
    fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("tpms-preview-shader"),
            source: ShaderSource::Wgsl(Cow::Borrowed(SHADER)),
        });

        let uniform = device.create_buffer(&BufferDescriptor {
            label: Some("tpms-preview-uniform"),
            size: UNIFORM_BYTES as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("tpms-preview-bind-group-layout"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("tpms-preview-bind-group"),
            layout: &bind_group_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &uniform,
                    offset: 0,
                    size: None,
                }),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("tpms-preview-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("tpms-preview-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format: target_format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            bind_group,
            uniform,
        }
    }
}

/// Build the preview pipeline and attach it to eframe's callback resources.
///
/// The pipeline and shader are validated once at startup. Any wgpu validation
/// error is captured by an error scope and returned instead of surfacing later as
/// an uncaptured error during painting.
///
/// # Errors
///
/// Returns [`PreviewInitError`] when wgpu rejects the shader or pipeline.
pub fn install(render_state: &RenderState) -> Result<(), PreviewInitError> {
    let device = &render_state.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let resources = PreviewResources::new(device, render_state.target_format);
    let error = pollster::block_on(scope.pop());
    if let Some(error) = error {
        return Err(PreviewInitError::new(error.to_string()));
    }
    render_state
        .renderer
        .write()
        .callback_resources
        .insert(resources);
    Ok(())
}

/// Callback that updates the uniform and draws the fullscreen triangle.
struct PreviewCallback {
    rect: egui::Rect,
    params: PreviewParams,
}

impl CallbackTrait for PreviewCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(resources) = callback_resources.get::<PreviewResources>() else {
            return Vec::new();
        };
        let pixels_per_point = screen_descriptor.pixels_per_point.max(0.01);
        let width_px = (self.rect.width() * pixels_per_point).max(1.0);
        let height_px = (self.rect.height() * pixels_per_point).max(1.0);
        let bytes = self.params.uniform_bytes(width_px, height_px);
        queue.write_buffer(&resources.uniform, 0, &bytes);
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        let Some(resources) = callback_resources.get::<PreviewResources>() else {
            return;
        };
        render_pass.set_pipeline(&resources.pipeline);
        render_pass.set_bind_group(0, &resources.bind_group, &[]);
        render_pass.draw(0..3, 0..1);
    }
}

/// Build a paint callback that draws one preview frame into `rect`.
pub fn paint_callback(rect: egui::Rect, params: PreviewParams) -> egui::PaintCallback {
    Callback::new_paint_callback(rect, PreviewCallback { rect, params })
}
