//! Draws a sheet with the graphics card into a texture of its own, which the interface then shows like a picture.
//!
//! The picture is drawn anew only when something about it changed: while the mouse drags a box over it, or a menu is open,
//! the finished one is shown again. It is twice as fine as the screen in both directions and smoothed on top of that, so
//! small lettering stays readable; it is drawn in tiles, so that the memory for this stays small.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use dimension_output::picture;
use eframe::egui;
use eframe::egui_wgpu::RenderState;
use eframe::wgpu::{self, util::DeviceExt as _};

use super::shapes::{Corner, Kind, Run, Segment, Shapes};
use dimension_geom::geom2d::{Box2, Pt};

/// Colours are mixed as they are stored, which is how the other pictures of a drawing are made as well.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SAMPLES: u32 = 4;
const TILE: u32 = 2048;
/// Uniform data for one tile, at the distance every card can do.
const STRIDE: u32 = 256;
/// The ground the sheet lies on.
pub const GROUND: [u8; 3] = [226, 229, 234];

/// What of the sheet the picture shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// Sheet millimetres at the upper left corner.
    pub corner: Pt,
    /// Pixels of the screen per millimetre.
    pub scale: f64,
    /// The size in pixels of the screen.
    pub size: [u32; 2],
    /// Items drawn in the colour of the selection.
    pub lit: Vec<String>,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct View {
    corner: [f32; 2],
    scale: f32,
    step: f32,
    tile: [f32; 2],
    size: [f32; 2],
}

/// The sheet as it lies in the memory of the graphics card.
struct Loaded {
    segments: wgpu::Buffer,
    corners: wgpu::Buffer,
    runs: Vec<Run>,
    items: Vec<String>,
    pictures: Vec<Option<wgpu::BindGroup>>,
}

struct Target {
    texture: wgpu::Texture,
    id: egui::TextureId,
    size: [u32; 2],
    step: u32,
}

pub struct Painter {
    state: RenderState,
    dark_lines: wgpu::RenderPipeline,
    light_lines: wgpu::RenderPipeline,
    triangles: wgpu::RenderPipeline,
    pictured: wgpu::RenderPipeline,
    view_layout: wgpu::BindGroupLayout,
    picture_layout: wgpu::BindGroupLayout,
    smooth: wgpu::Sampler,
    /// Where one tile is drawn, with several samples per pixel, and what comes of it.
    rough: wgpu::TextureView,
    tile: wgpu::Texture,
    /// The first corners are those of the paper itself.
    loaded: Option<Loaded>,
    target: Option<Target>,
    drawn: Option<Look>,
}

fn buffer(device: &wgpu::Device, contents: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("sheet"), contents, usage })
}

fn texture(device: &wgpu::Device, [width, height]: [u32; 2], samples: u32, usage: wgpu::TextureUsages) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sheet"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage,
        view_formats: &[],
    })
}

impl Painter {
    pub fn new(state: &RenderState) -> Self {
        let device = &state.device;
        let module = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let data = |ty, has_dynamic_offset| wgpu::BindingType::Buffer { ty, has_dynamic_offset, min_binding_size: None };
        let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view"),
            entries: &[
                entry(0, wgpu::ShaderStages::VERTEX, data(wgpu::BufferBindingType::Uniform, true)),
                entry(1, wgpu::ShaderStages::VERTEX, data(wgpu::BufferBindingType::Storage { read_only: true }, false)),
            ],
        });
        let picture_type = wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
        let picture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("picture"),
            entries: &[entry(0, wgpu::ShaderStages::FRAGMENT, picture_type), entry(1, wgpu::ShaderStages::FRAGMENT, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering))],
        });

        let over = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let least = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Min };
        let darker = wgpu::BlendState { color: least, alpha: least };
        let segment = wgpu::VertexBufferLayout {
            array_stride: size_of::<Segment>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Unorm8x4, 4 => Uint32, 5 => Uint32],
        };
        let corner = wgpu::VertexBufferLayout {
            array_stride: size_of::<Corner>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4, 2 => Uint32],
        };
        let pictured = wgpu::VertexBufferLayout { attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm16x2], ..corner.clone() };
        let pipeline = |vertex, fragment, buffer, topology, blend, groups: &[Option<&wgpu::BindGroupLayout>]| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(vertex), bind_group_layouts: groups, immediate_size: 0 });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vertex), compilation_options: wgpu::PipelineCompilationOptions::default(), buffers: &[Some(buffer)] },
                primitive: wgpu::PrimitiveState { topology, ..wgpu::PrimitiveState::default() },
                depth_stencil: None,
                multisample: wgpu::MultisampleState { count: SAMPLES, ..wgpu::MultisampleState::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (strip, list) = (wgpu::PrimitiveTopology::TriangleStrip, wgpu::PrimitiveTopology::TriangleList);
        let view_only = [Some(&view_layout)];
        let rough = texture(device, [TILE; 2], SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        Self {
            dark_lines: pipeline("line", "dark_line", segment.clone(), strip, darker, &view_only),
            light_lines: pipeline("line", "light_line", segment, strip, over, &view_only),
            triangles: pipeline("fill", "filled", corner, list, over, &view_only),
            pictured: pipeline("pictured", "from_picture", pictured, list, over, &[Some(&view_layout), Some(&picture_layout)]),
            smooth: device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..wgpu::SamplerDescriptor::default() }),
            rough: rough.create_view(&wgpu::TextureViewDescriptor::default()),
            tile: texture(device, [TILE; 2], 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC),
            view_layout,
            picture_layout,
            state: state.clone(),
            loaded: None,
            target: None,
            drawn: None,
        }
    }

    /// Take a sheet, or none, in place of the one before.
    pub fn load(&mut self, shapes: Option<Shapes>) {
        let device = &self.state.device;
        self.drawn = None;
        self.loaded = shapes.map(|shapes| {
            // An empty buffer cannot be bound.
            let segments = if shapes.segments.is_empty() { vec![Segment::default()] } else { shapes.segments };
            let corners = if shapes.corners.is_empty() { vec![Corner::default()] } else { shapes.corners };
            Loaded {
                segments: buffer(device, bytemuck::cast_slice(&segments), wgpu::BufferUsages::VERTEX),
                corners: buffer(device, bytemuck::cast_slice(&corners), wgpu::BufferUsages::VERTEX),
                pictures: shapes.pictures.iter().map(|path| self.picture(path)).collect(),
                runs: shapes.runs,
                items: shapes.items,
            }
        });
    }

    fn picture(&self, path: &str) -> Option<wgpu::BindGroup> {
        let picture = picture::load(path)?;
        let rgba: Vec<u8> = picture.pixels().chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        let size = wgpu::Extent3d { width: picture.width(), height: picture.height(), depth_or_array_layers: 1 };
        let texture = self.state.device.create_texture_with_data(
            &self.state.queue,
            &wgpu::TextureDescriptor {
                label: Some("picture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &rgba,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Some(self.state.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("picture"),
            layout: &self.picture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smooth) },
            ],
        }))
    }

    /// How many pixels of the finer picture make one of the screen, each way.
    fn step(&self, [width, height]: [u32; 2]) -> u32 {
        // Without a graphics card everything is drawn by the processor, and once must do.
        let slow = self.state.adapter.get_info().device_type == wgpu::DeviceType::Cpu;
        let most = self.state.device.limits().max_texture_dimension_2d;
        if slow || width.max(height) * 2 > most { 1 } else { 2 }
    }

    fn target(&mut self, size: [u32; 2]) -> &Target {
        let step = self.step(size);
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let made = texture(&self.state.device, size.map(|s| s * step), 1, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
            let view = made.create_view(&wgpu::TextureViewDescriptor::default());
            let mut renderer = self.state.renderer.write();
            let id = if let Some(old) = self.target.take() {
                renderer.update_egui_texture_from_wgpu_texture(&self.state.device, &view, wgpu::FilterMode::Linear, old.id);
                old.id
            } else {
                renderer.register_native_texture(&self.state.device, &view, wgpu::FilterMode::Linear)
            };
            drop(renderer);
            self.target = Some(Target { texture: made, id, size, step });
        }
        self.target.as_ref().expect("just made")
    }

    /// The picture of the sheet, `look.size` pixels of the screen large.
    pub fn show(&mut self, look: Look, paper: [f64; 2]) -> egui::TextureId {
        if self.drawn.as_ref() == Some(&look)
            && let Some(target) = &self.target
        {
            return target.id;
        }
        self.target(look.size);
        let target = self.target.as_ref().expect("just made");
        let (device, step) = (&self.state.device, target.step);
        let scale = look.scale * f64::from(step);
        let whole = look.size.map(|s| s * step);
        let tiles: Vec<[u32; 2]> = (0..whole[1]).step_by(TILE as usize).flat_map(|y| (0..whole[0]).step_by(TILE as usize).map(move |x| [x, y])).collect();

        let mut views = vec![0; tiles.len() * STRIDE as usize];
        for (place, tile) in views.chunks_mut(STRIDE as usize).zip(&tiles) {
            let view = View { corner: look.corner.map(|c| c as f32), scale: scale as f32, step: step as f32, tile: tile.map(|t| t as f32), size: [TILE as f32; 2] };
            place[..size_of::<View>()].copy_from_slice(bytemuck::bytes_of(&view));
        }
        let views = buffer(device, &views, wgpu::BufferUsages::UNIFORM);
        let items = self.loaded.as_ref().map_or(&[][..], |l| &l.items);
        let mut lit = vec![0_u32; items.len() / 32 + 1];
        for place in items.iter().enumerate().filter(|(_, item)| look.lit.contains(item)).map(|(i, _)| i + 1) {
            lit[place / 32] |= 1 << (place % 32);
        }
        let lit = buffer(device, bytemuck::cast_slice(&lit), wgpu::BufferUsages::STORAGE);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view"),
            layout: &self.view_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &views, offset: 0, size: wgpu::BufferSize::new(size_of::<View>() as u64) }) },
                wgpu::BindGroupEntry { binding: 1, resource: lit.as_entire_binding() },
            ],
        });
        let sheet = [[0.0, 0.0], [paper[0], 0.0], paper, [0.0, 0.0], paper, [0.0, paper[1]]].map(|at| Corner { at: at.map(|v| v as f32), colour: [255; 4], item: 0 });
        let sheet = buffer(device, bytemuck::cast_slice(&sheet), wgpu::BufferUsages::VERTEX);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("sheet") });
        let resolved = self.tile.create_view(&wgpu::TextureViewDescriptor::default());
        for (i, &tile) in tiles.iter().enumerate() {
            let [r, g, b] = GROUND.map(|c| f64::from(c) / 255.0);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sheet"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.rough,
                    depth_slice: None,
                    resolve_target: Some(&resolved),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }), store: wgpu::StoreOp::Discard },
                })],
                ..wgpu::RenderPassDescriptor::default()
            });
            let size = [0, 1].map(|axis| (whole[axis] - tile[axis]).min(TILE));
            pass.set_scissor_rect(0, 0, size[0], size[1]);
            pass.set_bind_group(0, &group, &[i as u32 * STRIDE]);
            pass.set_pipeline(&self.triangles);
            pass.set_vertex_buffer(0, sheet.slice(..));
            pass.draw(0..6, 0..1);
            if let Some(loaded) = &self.loaded {
                // The millimetres this tile shows, and a pixel more for the thinnest lines.
                let mm = |pixels: f64| pixels / scale;
                let (x, y) = (look.corner[0] + mm(f64::from(tile[0])), look.corner[1] - mm(f64::from(tile[1])));
                let shown = [x - mm(2.0), y - mm(f64::from(size[1]) + 2.0), x + mm(f64::from(size[0]) + 2.0), y + mm(2.0)];
                self.draw(&mut pass, loaded, shown);
            }
            drop(pass);
            let part = |texture, origin| wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin, aspect: wgpu::TextureAspect::All };
            encoder.copy_texture_to_texture(
                part(&self.tile, wgpu::Origin3d::ZERO),
                part(&target.texture, wgpu::Origin3d { x: tile[0], y: tile[1], z: 0 }),
                wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            );
        }
        self.state.queue.submit([encoder.finish()]);
        self.drawn = Some(look);
        target.id
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, loaded: &Loaded, shown: Box2) {
        let mut last = None;
        for run in &loaded.runs {
            if last != Some(run.kind) {
                let (pipeline, vertices) = match run.kind {
                    Kind::Lines => (&self.dark_lines, &loaded.segments),
                    Kind::LightLines => (&self.light_lines, &loaded.segments),
                    Kind::Triangles => (&self.triangles, &loaded.corners),
                    Kind::Picture(number) => {
                        let Some(group) = &loaded.pictures[number] else { continue };
                        pass.set_bind_group(1, group, &[]);
                        (&self.pictured, &loaded.corners)
                    }
                };
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, vertices.slice(..));
                last = Some(run.kind);
            }
            for range in visible(run, shown) {
                match run.kind {
                    Kind::Lines | Kind::LightLines => pass.draw(0..4, range),
                    Kind::Triangles | Kind::Picture(_) => pass.draw(range, 0..1),
                }
            }
        }
    }
}

/// The parts of a run that show, neighbours joined.
fn visible(run: &Run, shown: Box2) -> Vec<Range<u32>> {
    let mut out: Vec<Range<u32>> = Vec::new();
    for (range, b) in &run.chunks {
        if b[2] < shown[0] || b[0] > shown[2] || b[3] < shown[1] || b[1] > shown[3] {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => out.push(range.clone()),
        }
    }
    out
}

