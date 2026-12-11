//! Canvas GPU nativo (`wgpu`) para renderizar el escritorio remoto directamente desde `SharedSessionState` sin copias IPC.

use iced::mouse::{self, Button, Interaction, ScrollDelta};
use iced::wgpu;
use iced::widget::shader::{self, Action, Pipeline, Primitive, Viewport};
use iced::{Event, Point, Rectangle};
use randydesk_core::session::SharedSessionState;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const WGSL_SRC: &str = r#"
struct Uniforms {
    rect_offset: vec2<f32>,
    rect_scale: vec2<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var frame_tex: texture_2d<f32>;
@group(0) @binding(2) var frame_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let p = positions[idx];
    let norm = uniforms.rect_offset + p * uniforms.rect_scale;
    let ndc = vec2<f32>(norm.x * 2.0 - 1.0, 1.0 - norm.y * 2.0);
    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = p;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(frame_tex, frame_sampler, in.uv);
}
"#;

/// Modo de escalado del escritorio remoto dentro del lienzo GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomMode {
    Fit,
    Native,
}

/// Eventos de entrada generados por interacción directa con el lienzo remoto GPU.
#[derive(Debug, Clone)]
pub enum RemoteCanvasEvent {
    MouseMove { x_norm: f32, y_norm: f32 },
    MouseButton { x_norm: f32, y_norm: f32, button: u8, down: bool },
    MouseWheel { delta_x: i16, delta_y: i16 },
    HoverCursorNorm { x_norm: f32, y_norm: f32 },
}

/// Programa `shader::Program` que enlaza el framebuffer compartido con la GPU y traduce puntero/rueda.
pub struct RemoteCanvasProgram {
    pub session_id: String,
    pub shared: Option<Arc<Mutex<SharedSessionState>>>,
    pub frame_w: u32,
    pub frame_h: u32,
    pub frame_seq: u64,
    pub cursor_css: String,
    pub zoom_mode: ZoomMode,
    pub view_only: bool,
    pub input_blocked: bool,
}

#[derive(Default)]
pub struct RemoteCanvasState {
    pub last_video_rect: Rectangle,
}

/// Calcula el rectángulo de video dentro de `bounds` preservando la relación de aspecto.
pub fn compute_video_rect(bounds: Rectangle, frame_w: u32, frame_h: u32, zoom: ZoomMode) -> Rectangle {
    if frame_w == 0 || frame_h == 0 || bounds.width <= 1.0 || bounds.height <= 1.0 {
        return bounds;
    }
    let fw = frame_w as f32;
    let fh = frame_h as f32;
    let (draw_w, draw_h) = match zoom {
        ZoomMode::Fit => {
            let scale = (bounds.width / fw).min(bounds.height / fh);
            ((fw * scale).max(1.0), (fh * scale).max(1.0))
        }
        ZoomMode::Native => (fw, fh),
    };
    let ox = bounds.x + (bounds.width - draw_w) * 0.5;
    let oy = bounds.y + (bounds.height - draw_h) * 0.5;
    Rectangle {
        x: ox,
        y: oy,
        width: draw_w,
        height: draw_h,
    }
}

fn point_to_norm(pos: Point, rect: Rectangle) -> Option<(f32, f32)> {
    if rect.width <= 1.0 || rect.height <= 1.0 {
        return None;
    }
    let x = ((pos.x - rect.x) / rect.width).clamp(0.0, 1.0);
    let y = ((pos.y - rect.y) / rect.height).clamp(0.0, 1.0);
    Some((x, y))
}

fn map_iced_button(btn: Button) -> Option<u8> {
    match btn {
        Button::Left => Some(0),
        Button::Middle => Some(1),
        Button::Right => Some(2),
        Button::Back => Some(3),
        Button::Forward => Some(4),
        Button::Other(_) => None,
    }
}

fn css_cursor_to_interaction(css: &str) -> Interaction {
    match css {
        "pointer" => Interaction::Pointer,
        "text" => Interaction::Text,
        "crosshair" => Interaction::Crosshair,
        "move" => Interaction::Move,
        "grab" => Interaction::Grab,
        "grabbing" => Interaction::Grabbing,
        "ew-resize" => Interaction::ResizingHorizontally,
        "ns-resize" => Interaction::ResizingVertically,
        "nesw-resize" => Interaction::ResizingDiagonallyUp,
        "nwse-resize" => Interaction::ResizingDiagonallyDown,
        "not-allowed" => Interaction::NotAllowed,
        "wait" | "progress" => Interaction::Progress,
        _ => Interaction::Idle,
    }
}

impl shader::Program<RemoteCanvasEvent> for RemoteCanvasProgram {
    type State = RemoteCanvasState;
    type Primitive = RemoteFramePrimitive;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<RemoteCanvasEvent>> {
        let video_rect = compute_video_rect(bounds, self.frame_w, self.frame_h, self.zoom_mode);
        state.last_video_rect = video_rect;

        if self.input_blocked {
            return None;
        }

        let pos = cursor.position_in(bounds).map(|rel| Point::new(bounds.x + rel.x, bounds.y + rel.y))?;

        if let Event::Mouse(mouse_ev) = event {
            let (x_norm, y_norm) = point_to_norm(pos, video_rect)?;
            match mouse_ev {
                mouse::Event::CursorMoved { .. } => {
                    if self.view_only {
                        return Some(Action::publish(RemoteCanvasEvent::HoverCursorNorm {
                            x_norm,
                            y_norm,
                        }));
                    }
                    return Some(Action::publish(RemoteCanvasEvent::MouseMove {
                        x_norm,
                        y_norm,
                    }));
                }
                mouse::Event::ButtonPressed(btn) if !self.view_only => {
                    if let Some(code) = map_iced_button(*btn) {
                        return Some(
                            Action::publish(RemoteCanvasEvent::MouseButton {
                                x_norm,
                                y_norm,
                                button: code,
                                down: true,
                            })
                            .and_capture(),
                        );
                    }
                }
                mouse::Event::ButtonReleased(btn) if !self.view_only => {
                    if let Some(code) = map_iced_button(*btn) {
                        return Some(
                            Action::publish(RemoteCanvasEvent::MouseButton {
                                x_norm,
                                y_norm,
                                button: code,
                                down: false,
                            })
                            .and_capture(),
                        );
                    }
                }
                mouse::Event::WheelScrolled { delta } if !self.view_only => {
                    // En Iced/winit: y > 0 = subir (mismo signo nativo que Win32 MOUSEEVENTF_WHEEL).
                    // Horizontal: en Win32 MOUSEEVENTF_HWHEEL > 0 = derecha, en winit x < 0 = derecha.
                    let (dx, dy) = match *delta {
                        ScrollDelta::Lines { x, y } => (
                            (-x * 120.0).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16,
                            (y * 120.0).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16,
                        ),
                        ScrollDelta::Pixels { x, y } => (
                            (-x * 2.0).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16,
                            (y * 2.0).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16,
                        ),
                    };
                    if dx != 0 || dy != 0 {
                        return Some(
                            Action::publish(RemoteCanvasEvent::MouseWheel {
                                delta_x: dx,
                                delta_y: dy,
                            })
                            .and_capture(),
                        );
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: mouse::Cursor,
        bounds: Rectangle,
    ) -> Self::Primitive {
        let video_rect = compute_video_rect(bounds, self.frame_w, self.frame_h, self.zoom_mode);
        let rel_ox = if bounds.width > 0.0 {
            (video_rect.x - bounds.x) / bounds.width
        } else {
            0.0
        };
        let rel_oy = if bounds.height > 0.0 {
            (video_rect.y - bounds.y) / bounds.height
        } else {
            0.0
        };
        let rel_sx = if bounds.width > 0.0 {
            video_rect.width / bounds.width
        } else {
            1.0
        };
        let rel_sy = if bounds.height > 0.0 {
            video_rect.height / bounds.height
        } else {
            1.0
        };

        RemoteFramePrimitive {
            session_id: self.session_id.clone(),
            shared: self.shared.clone(),
            expected_seq: self.frame_seq,
            rect_offset: [rel_ox, rel_oy],
            rect_scale: [rel_sx, rel_sy],
        }
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Interaction {
        if !self.input_blocked && cursor.is_over(bounds) {
            css_cursor_to_interaction(&self.cursor_css)
        } else {
            Interaction::default()
        }
    }
}

/// Primitiva GPU ligera pasada a `wgpu` por cuadro sin clonar el búfer RGBA.
#[derive(Clone)]
pub struct RemoteFramePrimitive {
    session_id: String,
    shared: Option<Arc<Mutex<SharedSessionState>>>,
    expected_seq: u64,
    rect_offset: [f32; 2],
    rect_scale: [f32; 2],
}

impl std::fmt::Debug for RemoteFramePrimitive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteFramePrimitive")
            .field("session_id", &self.session_id)
            .field("expected_seq", &self.expected_seq)
            .finish()
    }
}

struct SessionTextureSlot {
    width: u32,
    height: u32,
    uploaded_seq: u64,
    texture: wgpu::Texture,
    uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// Pipeline `wgpu` persistente compartido entre todas las pestañas de sesión activa.
pub struct RemoteFramePipeline {
    render_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    tex_format: wgpu::TextureFormat,
    slots: HashMap<String, SessionTextureSlot>,
    active_ids_this_frame: Vec<String>,
}

impl Pipeline for RemoteFramePipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("randydesk_remote_frame_wgsl"),
            source: wgpu::ShaderSource::Wgsl(WGSL_SRC.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("randydesk_remote_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("randydesk_remote_pl"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let render_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("randydesk_remote_rp"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("randydesk_remote_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let tex_format = if format.is_srgb() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };

        Self {
            render_pipeline,
            bind_group_layout,
            sampler,
            tex_format,
            slots: HashMap::new(),
            active_ids_this_frame: Vec::new(),
        }
    }

    fn trim(&mut self) {
        if self.slots.len() > 4 {
            let keep = &self.active_ids_this_frame;
            self.slots.retain(|k, _| keep.iter().any(|a| a == k));
        }
        self.active_ids_this_frame.clear();
    }
}

impl Primitive for RemoteFramePrimitive {
    type Pipeline = RemoteFramePipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        pipeline.active_ids_this_frame.push(self.session_id.clone());

        let Some(shared_arc) = self.shared.as_ref() else {
            return;
        };
        let Ok(guard) = shared_arc.lock() else {
            return;
        };
        let w = guard.last_frame_w;
        let h = guard.last_frame_h;
        let seq = guard.frame_seq;
        let expected_bytes = (w as usize) * (h as usize) * 4;
        if w == 0 || h == 0 || guard.last_frame_rgba.len() < expected_bytes {
            return;
        }

        let needs_alloc = pipeline
            .slots
            .get(&self.session_id)
            .is_none_or(|s| s.width != w || s.height != h);

        if needs_alloc {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("randydesk_remote_tex"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: pipeline.tex_format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("randydesk_remote_uniforms"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("randydesk_remote_bg"),
                layout: &pipeline.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                    },
                ],
            });
            pipeline.slots.insert(
                self.session_id.clone(),
                SessionTextureSlot {
                    width: w,
                    height: h,
                    uploaded_seq: 0,
                    texture,
                    uniform_buf,
                    bind_group,
                },
            );
        }

        if let Some(slot) = pipeline.slots.get_mut(&self.session_id) {
            if slot.uploaded_seq != seq {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &slot.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &guard.last_frame_rgba[..expected_bytes],
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w * 4),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                slot.uploaded_seq = seq;
            }
            let mut uniform_bytes = [0u8; 16];
            uniform_bytes[0..4].copy_from_slice(&self.rect_offset[0].to_le_bytes());
            uniform_bytes[4..8].copy_from_slice(&self.rect_offset[1].to_le_bytes());
            uniform_bytes[8..12].copy_from_slice(&self.rect_scale[0].to_le_bytes());
            uniform_bytes[12..16].copy_from_slice(&self.rect_scale[1].to_le_bytes());
            queue.write_buffer(&slot.uniform_buf, 0, &uniform_bytes);
        }
    }

    fn draw(&self, pipeline: &Self::Pipeline, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        if let Some(slot) = pipeline.slots.get(&self.session_id) {
            if slot.uploaded_seq > 0 {
                render_pass.set_pipeline(&pipeline.render_pipeline);
                render_pass.set_bind_group(0, &slot.bind_group, &[]);
                render_pass.draw(0..6, 0..1);
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{compute_video_rect, point_to_norm, ZoomMode};
    use iced::{Point, Rectangle};

    #[test]
    fn computes_aspect_ratio_fit_and_native_rects() {
        let bounds = Rectangle {
            x: 0.0,
            y: 42.0,
            width: 1000.0,
            height: 800.0,
        };
        let fit = compute_video_rect(bounds, 1920, 1080, ZoomMode::Fit);
        assert!((fit.width - 1000.0).abs() < 0.5);
        assert!((fit.height - 562.5).abs() < 0.5);
        assert!((fit.y - (42.0 + 118.75)).abs() < 0.5);

        let native = compute_video_rect(bounds, 1280, 720, ZoomMode::Native);
        assert_eq!(native.width, 1280.0);
        assert_eq!(native.height, 720.0);

        let center = point_to_norm(Point::new(500.0, 42.0 + 400.0), fit).unwrap();
        assert!((center.0 - 0.5).abs() < 0.01);
        assert!((center.1 - 0.5).abs() < 0.01);
    }
}
