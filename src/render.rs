//! Offscreen wgpu renderer. The rack is drawn in layers.rs; this has the GPU, the
//! inputs that every shader reads, and the way back to memory.

mod layers;

use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};

use crate::audio::{Analyser, Levels, SPECTRUM_BANDS, SPECTRUM_HISTORY, WAVE_POINTS};
pub use layers::{Blend, Layer, MAX_FADES};

const FEEDBACK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Must match `Uniforms` in the WGSL.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Uniforms {
    pub resolution: [f32; 2],
    pub time: f32,
    pub dt: f32,
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    pub beat: f32,
    pub scroll: f32,
    pub beats: f32,
    pub clock: f32,
    pub drop: f32,
    pub drops: f32,
    unused: f32,
}

impl Uniforms {
    pub fn new(size: (u32, u32), time: f32, dt: f32, l: Levels, scroll: f32) -> Self {
        Self {
            resolution: [size.0 as f32, size.1 as f32],
            time,
            dt,
            bass: l.bass,
            mid: l.mid,
            treble: l.treble,
            beat: l.beat,
            scroll,
            beats: l.beats,
            clock: l.clock,
            drop: l.drop,
            drops: l.drops,
            unused: 0.0,
        }
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub gpu_name: String,
    uniforms: wgpu::Buffer,
    wave: wgpu::Buffer,
    spectrum: wgpu::Buffer,
    sampler: wgpu::Sampler,
    glyphs: wgpu::TextureView,
    targets: Targets,
    /// Set up when the rack is first used.
    layers: Option<layers::Layers>,
}

/// Everything that depends on the picture size.
struct Targets {
    width: u32,
    height: u32,
    output: wgpu::Texture,
    readback: wgpu::Buffer,
    padded_row: u32,
}

impl Renderer {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .context("no usable GPU found")?;
        // By default, memory is taken in such large steps that the picture stops for
        // up to half a second when it takes one.
        let options = wgpu::DeviceDescriptor {
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&options))
            .context("could not open the GPU")?;

        let make_buffer = |size, usage| make_buffer(&device, size, usage);
        let uniforms = make_buffer(size_of::<Uniforms>(), wgpu::BufferUsages::UNIFORM);
        let wave = make_buffer(WAVE_POINTS * 4, wgpu::BufferUsages::STORAGE);
        let spectrum = make_buffer(
            SPECTRUM_BANDS * SPECTRUM_HISTORY * 4,
            wgpu::BufferUsages::STORAGE,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::MirrorRepeat,
            address_mode_v: wgpu::AddressMode::MirrorRepeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let glyphs = load_glyphs(&device, &queue)?;
        let targets = Targets::new(&device, width, height);
        let gpu_name = adapter.get_info().name;
        Ok(Self {
            device,
            queue,
            gpu_name,
            uniforms,
            wave,
            spectrum,
            sampler,
            glyphs,
            targets,
            layers: None,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.targets.width, self.targets.height)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) != self.size() {
            self.targets = Targets::new(&self.device, width, height);
        }
    }

    fn upload(&self, uniforms: &Uniforms, audio: &Analyser) {
        self.queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(uniforms));
        self.queue
            .write_buffer(&self.wave, 0, bytemuck::cast_slice(&audio.wave));
        self.queue
            .write_buffer(&self.spectrum, 0, bytemuck::cast_slice(&audio.spectrum));
    }

    /// Submits the drawing, waits for it, and copies the output into `pixels`.
    fn read_back(&self, mut encoder: wgpu::CommandEncoder, pixels: &mut Vec<u8>) -> Result<()> {
        let t = &self.targets;
        encoder.copy_texture_to_buffer(
            t.output.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &t.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(t.padded_row),
                    rows_per_image: None,
                },
            },
            t.output.size(),
        );
        self.queue.submit([encoder.finish()]);

        t.readback.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely())?;
        {
            let mapped = t
                .readback
                .get_mapped_range(..)
                .context("could not read the frame back")?;
            pixels.clear();
            for row in mapped.chunks(t.padded_row as usize) {
                pixels.extend_from_slice(&row[..t.width as usize * 4]);
            }
        }
        t.readback.unmap();
        Ok(())
    }
}

/// What the bindings in common.wgsl hold.
fn make_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let buffer = |ty| wgpu::BindingType::Buffer {
        ty,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let texture = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let entries = [
        entry(0, buffer(wgpu::BufferBindingType::Uniform)),
        entry(
            1,
            buffer(wgpu::BufferBindingType::Storage { read_only: true }),
        ),
        entry(2, texture),
        entry(
            3,
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        ),
        entry(4, buffer(wgpu::BufferBindingType::Uniform)),
        entry(
            5,
            buffer(wgpu::BufferBindingType::Storage { read_only: true }),
        ),
        entry(6, texture),
        entry(7, buffer(wgpu::BufferBindingType::Uniform)),
        entry(8, texture),
    ];
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &entries,
    })
}

/// The symbols that shaders can draw. See tools/glyphs.py.
fn load_glyphs(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<wgpu::TextureView> {
    let file = include_bytes!("shaders/glyphs.png");
    let mut reader = png::Decoder::new(std::io::Cursor::new(file)).read_info()?;
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .context("the glyphs are too big")?
    ];
    let info = reader.next_frame(&mut pixels)?;
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let format = wgpu::TextureFormat::R8Unorm;
    let sheet = picture(device, info.width, info.height, format, usage);
    queue.write_texture(
        sheet.as_image_copy(),
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(info.width),
            rows_per_image: None,
        },
        sheet.size(),
    );
    Ok(sheet.create_view(&Default::default()))
}

fn make_buffer(device: &wgpu::Device, size: usize, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: size as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// A texture to draw into.
fn picture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// Runs one full-screen pass.
fn draw(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    bind: &wgpu::BindGroup,
    view: &wgpu::TextureView,
) {
    let mut pass = clear(encoder, view);
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind, &[]);
    pass.draw(0..3, 0..1);
}

/// Starts a pass on a black picture, and only blackens it if nothing is drawn.
fn clear<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

/// Compiles one of the passes in common.wgsl, along with a component.
fn compile(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    source: &str,
    pass: &str,
    format: wgpu::TextureFormat,
) -> Result<wgpu::RenderPipeline, String> {
    // Without a scope, wgpu treats a shader error as fatal.
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("component"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let info = pollster::block_on(shader.get_compilation_info());
    if let Some(m) = info
        .messages
        .iter()
        .find(|m| m.message_type == wgpu::CompilationMessageType::Error)
    {
        let line = m
            .location
            .map(|l| format!("line {}: ", l.line_number))
            .unwrap_or_default();
        return Err(line + &one_line(&m.message));
    }
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(pass),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("fullscreen"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(pass),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    match pollster::block_on(scope.pop()) {
        Some(e) => Err(one_line(&e.to_string())),
        None => Ok(pipeline),
    }
}

/// Trims a compiler message to what matters, to fit the status line: drops the
/// drawing of the source code and the wrapper text around the actual cause.
fn one_line(message: &str) -> String {
    let useful = message.lines().map(str::trim).filter(|l| {
        !l.is_empty()
            && !l.contains(['│', '┌'])
            && ![
                "Validation Error",
                "Caused by:",
                "In Device::",
                "Error matching",
            ]
            .iter()
            .any(|p| l.starts_with(p))
    });
    let text = useful
        .map(|l| l.trim_start_matches("= "))
        .collect::<Vec<_>>()
        .join(": ");
    match text.split_once(" error: ") {
        Some((prefix, rest)) if prefix.starts_with("Shader") => rest.to_owned(),
        _ => text,
    }
}

impl Targets {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let padded_row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: padded_row as u64 * height as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let output = picture(
            device,
            width,
            height,
            OUTPUT_FORMAT,
            wgpu::TextureUsages::COPY_SRC,
        );
        Self {
            width,
            height,
            output,
            readback,
            padded_row,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trails_survive_a_resize() {
        let mut r = Renderer::new(64, 36).unwrap();
        // Draws a spot right of the middle once, then only remembers it.
        let source = "struct Params { unused: f32 };
            fn part(p: vec2f) -> vec3f {
                let spot = step(length(p - vec2f(0.8, 0.0)), 0.3) * me.phase;
                return before(p) + spot;
            }";
        r.load_component("spot", &crate::rack::complete(source))
            .unwrap();
        let frame = |r: &mut Renderer, phase| {
            let levels = Levels::default();
            let size = r.size();
            let u = Uniforms::new(size, 0.0, 0.01, levels, 0.0);
            let layer = Layer {
                id: 1,
                component: "spot",
                amount: 1.0,
                phase,
                params: vec![0.0],
            };
            let mut pixels = Vec::new();
            r.frame_layers(&u, &Analyser::new(), &[layer], &mut pixels)
                .unwrap();
            // How bright it is at a point, given as in the shaders.
            move |x: f32| {
                let half = size.1 as f32 / 2.0;
                let column = (size.0 as f32 / 2.0 + x * half) as usize;
                pixels[(size.1 as usize / 2 * size.0 as usize + column) * 4]
            }
        };
        let _ = frame(&mut r, 1.0);
        // Wider, narrower, and taller, as when a sidebar or full screen comes and goes.
        for (width, height) in [(110, 36), (110, 40), (70, 36)] {
            r.resize(width, height);
            for _ in 0..2 {
                let at = frame(&mut r, 0.0);
                assert!(at(0.8) > 150 && at(0.0) < 10, "{width} by {height}");
            }
        }
    }

    /// Needs a GPU, or a software Vulkan driver.
    #[test]
    fn broken_shaders_are_reported() {
        let mut r = Renderer::new(16, 16).unwrap();
        let source = crate::rack::complete(include_str!("shaders/components/cube.wgsl"));
        r.load_component("cube", &source).unwrap();
        for (from, to, want) in [
            ("length(in.uv - 0.5);", "length(in.uv - 0.5;", "line "),
            (
                "let edge = length(in.uv - 0.5);",
                "let edge = in.uv + 1i;",
                "line ",
            ),
            ("fn feedback", "fn fedback", "feedback"),
            ("@binding(3) var smp", "@binding(9) var smp", "binding"),
        ] {
            assert!(source.contains(from));
            let broken = source.replace(from, to);
            let error = r.load_component("cube", &broken).unwrap_err();
            println!("{error}");
            assert!(error.contains(want) && !error.contains('\n'), "{error}");
        }
    }
}
