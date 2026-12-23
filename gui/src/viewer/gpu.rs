//! wgpu pipelines, buffers and the egui paint callback.

use std::sync::Arc;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use wgpu::util::DeviceExt as _;

use super::cloud::{CLASS_COLORS, HEIGHT_RAMP, INTENSITY_GREY, Vertex};

/// Points per vertex buffer: 48 MB, far below the default 256 MB buffer limit.
const CHUNK: usize = 2_000_000;

/// [`Uniforms::new`]'s `shown` when nothing is isolated: one bit per segment index.
pub const ALL_SEGMENTS: [u32; 8] = [u32::MAX; 8];

/// A cloud on the GPU. Each has uniforms of its own: egui prepares every draw of a frame before
/// it paints one.
pub struct Cloud {
    chunks: Vec<(wgpu::Buffer, u32)>,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    mvp: [[f32; 4]; 4],
    viewport: [f32; 2],
    size: f32,
    mode: u32,
    lo: f32,
    span: f32,
    grey: [f32; 2],
    /// The segments to draw, one bit each.
    shown: [u32; 8],
    /// Flight line colour of each segment index, 4 bits each.
    slots: [u32; 32],
    /// 0: the colour slot of the vertex is used (a cloud without segments).
    by_segment: u32,
    pad: u32,
    /// Only points with a time in this range are drawn.
    window: [f32; 2],
    ramp: [[f32; 4]; 10],
    classes: [[f32; 4]; 8],
}

fn unit(c: [u8; 3]) -> [f32; 4] {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    [r, g, b, 1.0]
}

impl Uniforms {
    pub fn new(
        mvp: [[f32; 4]; 4],
        viewport: [f32; 2],
        size: f32,
        mode: u32,
        range: (f32, f32),
        shown: [u32; 8],
    ) -> Self {
        Self {
            mvp,
            viewport,
            size,
            mode,
            lo: range.0,
            // A constant value must not divide by zero.
            span: (range.1 - range.0).max(1e-6),
            grey: INTENSITY_GREY.map(|v| f32::from(v) / 255.0),
            shown,
            slots: [0; 32],
            by_segment: 0,
            pad: 0,
            window: super::overlay::ALL_TIMES,
            ramp: HEIGHT_RAMP.map(unit),
            classes: CLASS_COLORS.map(unit),
        }
    }

    /// Colours flight lines by segment index, not by the slot stored in the vertex.
    pub fn slots(mut self, slots: [u32; 32]) -> Self {
        (self.slots, self.by_segment) = (slots, 1);
        self
    }

    /// Draws only points with a time in `window`.
    pub fn window(mut self, window: [f32; 2]) -> Self {
        self.window = window;
        self
    }
}

/// Created once per viewer; loading a cloud only makes its buffers.
pub struct Pipeline {
    quads: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

impl Pipeline {
    /// The window needs `NativeOptions::depth_buffer = 32`.
    pub fn new(rs: &egui_wgpu::RenderState) -> Self {
        let device = &rs.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cloud"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cloud"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Uint32, 2 => Unorm8x4, 3 => Float32
        ];
        let pipeline = |entry, step_mode, topology| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode,
                        attributes: &attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                // egui clears the depth buffer to 1.0 every frame.
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(rs.target_format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            quads: pipeline(
                "vs_quad",
                wgpu::VertexStepMode::Instance,
                wgpu::PrimitiveTopology::TriangleStrip,
            ),
            points: pipeline(
                "vs_point",
                wgpu::VertexStepMode::Vertex,
                wgpu::PrimitiveTopology::PointList,
            ),
            layout,
        }
    }
}

/// Uploads in chunks. Callable from a worker thread.
pub fn upload(device: &wgpu::Device, pipeline: &Pipeline, vertices: &[Vertex]) -> Cloud {
    let chunks = vertices
        .chunks(CHUNK)
        .map(|chunk| {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("cloud chunk"),
                contents: bytemuck::cast_slice(chunk),
                usage: wgpu::BufferUsages::VERTEX,
            });
            (buffer, chunk.len() as u32)
        })
        .collect();
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("cloud uniforms"),
        size: size_of::<Uniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("cloud"),
        layout: &pipeline.layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: uniforms.as_entire_binding(),
        }],
    });
    Cloud {
        chunks,
        uniforms,
        bind,
    }
}

/// One frame's draw. It owns handles to everything, so dropping the viewer frees the GPU.
pub struct Draw {
    pub pipeline: Arc<Pipeline>,
    pub cloud: Arc<Cloud>,
    pub uniforms: Uniforms,
    /// Single-pixel points instead of quads.
    pub single_pixel: bool,
}

impl egui_wgpu::CallbackTrait for Draw {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        _resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        queue.write_buffer(&self.cloud.uniforms, 0, bytemuck::bytes_of(&self.uniforms));
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _resources: &egui_wgpu::CallbackResources,
    ) {
        pass.set_pipeline(if self.single_pixel {
            &self.pipeline.points
        } else {
            &self.pipeline.quads
        });
        pass.set_bind_group(0, &self.cloud.bind, &[]);
        for (buffer, len) in &self.cloud.chunks {
            pass.set_vertex_buffer(0, buffer.slice(..));
            if self.single_pixel {
                pass.draw(0..*len, 0..1);
            } else {
                pass.draw(0..4, 0..*len);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layout of `U` in `shader.wgsl`.
    #[test]
    fn uniforms_match_the_shader_layout() {
        assert_eq!(std::mem::offset_of!(Uniforms, shown), 96);
        assert_eq!(std::mem::offset_of!(Uniforms, window), 264);
        assert_eq!(std::mem::offset_of!(Uniforms, ramp), 272);
        assert_eq!(std::mem::offset_of!(Uniforms, classes), 432);
        assert_eq!(size_of::<Uniforms>(), 560);
    }
}
