//! Offscreen wgpu renderer: a feedback pass, a display pass, then readback.

mod layers;

use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};

use crate::audio::{Analyser, Levels, SPECTRUM_BANDS, SPECTRUM_HISTORY, WAVE_POINTS};
use crate::panel::MAX_PARAMS;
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
    pub travel: f32,
    pub scroll: f32,
    pub beats: f32,
    /// Keeps the size a multiple of 8 bytes, as WGSL requires.
    pub unused: f32,
}

impl Uniforms {
    pub fn new(size: (u32, u32), time: f32, dt: f32, l: Levels, travel: f32, scroll: f32) -> Self {
        Self {
            resolution: [size.0 as f32, size.1 as f32],
            time,
            dt,
            bass: l.bass,
            mid: l.mid,
            treble: l.treble,
            beat: l.beat,
            travel,
            scroll,
            beats: l.beats,
            unused: 0.0,
        }
    }
}

/// What every shader can read, and never changes.
struct Fixed {
    sampler: wgpu::Sampler,
    glyphs: wgpu::TextureView,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub gpu_name: String,
    layout: wgpu::BindGroupLayout,
    pipelines: Pipelines,
    uniforms: wgpu::Buffer,
    wave: wgpu::Buffer,
    params: wgpu::Buffer,
    spectrum: wgpu::Buffer,
    fixed: Fixed,
    targets: Targets,
    /// Set up when the rack is first used.
    layers: Option<layers::Layers>,
}

/// Everything that depends on the shader source.
struct Pipelines {
    feedback: wgpu::RenderPipeline,
    display: wgpu::RenderPipeline,
}

/// Everything that depends on the picture size.
struct Targets {
    width: u32,
    height: u32,
    /// Two feedback textures: each frame reads one and writes the other.
    views: [wgpu::TextureView; 2],
    /// `binds[i]` reads from `views[i]`.
    binds: [wgpu::BindGroup; 2],
    current: usize,
    output: wgpu::Texture,
    readback: wgpu::Buffer,
    padded_row: u32,
}

impl Renderer {
    /// Starts with the first built-in effect.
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

        let layout = make_layout(&device, false);
        let pipelines = Pipelines::new(
            &device,
            &layout,
            &crate::effects::Effects::built_in().source(),
        )
        .map_err(anyhow::Error::msg)?;

        let make_buffer = |size, usage| make_buffer(&device, size, usage);
        let uniforms = make_buffer(size_of::<Uniforms>(), wgpu::BufferUsages::UNIFORM);
        let wave = make_buffer(WAVE_POINTS * 4, wgpu::BufferUsages::STORAGE);
        let params = make_buffer(MAX_PARAMS * 4, wgpu::BufferUsages::UNIFORM);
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
        let fixed = Fixed { sampler, glyphs };

        let targets = Targets::new(
            &device,
            &layout,
            [&uniforms, &wave, &params, &spectrum],
            &fixed,
            width,
            height,
        );
        let gpu_name = adapter.get_info().name;
        Ok(Self {
            device,
            queue,
            gpu_name,
            layout,
            pipelines,
            uniforms,
            wave,
            params,
            spectrum,
            fixed,
            targets,
            layers: None,
        })
    }

    fn new_targets(&self, width: u32, height: u32) -> Targets {
        Targets::new(
            &self.device,
            &self.layout,
            [&self.uniforms, &self.wave, &self.params, &self.spectrum],
            &self.fixed,
            width,
            height,
        )
    }

    pub fn size(&self) -> (u32, u32) {
        (self.targets.width, self.targets.height)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) != self.size() {
            let new = self.new_targets(width, height);
            // Carry the middle of the picture over, so the trails don't restart.
            let old = &self.targets;
            let (w, h) = (width.min(old.width), height.min(old.height));
            let centred = |t: &Targets| wgpu::Origin3d {
                x: (t.width - w) / 2,
                y: (t.height - h) / 2,
                z: 0,
            };
            let mut encoder = self.device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: centred(old),
                    ..old.views[old.current].texture().as_image_copy()
                },
                wgpu::TexelCopyTextureInfo {
                    origin: centred(&new),
                    ..new.views[new.current].texture().as_image_copy()
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            self.queue.submit([encoder.finish()]);
            self.targets = new;
        }
    }

    /// Switches to new shader source. If it doesn't compile, the old shader
    /// stays in use and the error says why. `fresh` starts from a black picture;
    /// otherwise the new shader inherits the old one's.
    pub fn reload(&mut self, source: &str, fresh: bool) -> Result<(), String> {
        self.pipelines = Pipelines::new(&self.device, &self.layout, source)?;
        if !fresh {
            return Ok(());
        }
        // A bad value (NaN) left behind by a broken
        // edit would otherwise feed back for ever.
        let (width, height) = self.size();
        self.targets = self.new_targets(width, height);
        Ok(())
    }

    /// Draws one frame and writes it into `pixels` as tightly packed RGBA.
    pub fn frame(
        &mut self,
        uniforms: &Uniforms,
        audio: &Analyser,
        params: &[f32],
        pixels: &mut Vec<u8>,
    ) -> Result<()> {
        self.upload(uniforms, audio);
        self.queue
            .write_buffer(&self.params, 0, bytemuck::cast_slice(params));

        let t = &mut self.targets;
        let (from, to) = (t.current, 1 - t.current);
        t.current = to;
        let output_view = t.output.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        for (pipeline, bind, view) in [
            (&self.pipelines.feedback, &t.binds[from], &t.views[to]),
            (&self.pipelines.display, &t.binds[to], &output_view),
        ] {
            draw(&mut encoder, pipeline, bind, view);
        }
        self.read_back(encoder, pixels)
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

/// The rack's components have two bindings more than the effects.
fn make_layout(device: &wgpu::Device, rack: bool) -> wgpu::BindGroupLayout {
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
        entry(8, texture),
        entry(6, texture),
        entry(7, buffer(wgpu::BufferBindingType::Uniform)),
    ];
    let used = if rack { &entries[..] } else { &entries[..7] };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: used,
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

/// `buffers` are the uniforms, wave, params and spectrum. `rack` is what a
/// component also needs: the picture underneath and its own state.
fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffers: [&wgpu::Buffer; 4],
    fixed: &Fixed,
    previous: &wgpu::TextureView,
    rack: Option<(&wgpu::TextureView, &wgpu::Buffer)>,
) -> wgpu::BindGroup {
    let [uniforms, wave, params, spectrum] = buffers;
    let mut entries = vec![
        wgpu::BindGroupEntry {
            binding: 0,
            resource: uniforms.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
            binding: 1,
            resource: wave.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
            binding: 2,
            resource: wgpu::BindingResource::TextureView(previous),
        },
        wgpu::BindGroupEntry {
            binding: 3,
            resource: wgpu::BindingResource::Sampler(&fixed.sampler),
        },
        wgpu::BindGroupEntry {
            binding: 4,
            resource: params.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
            binding: 5,
            resource: spectrum.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
            binding: 8,
            resource: wgpu::BindingResource::TextureView(&fixed.glyphs),
        },
    ];
    if let Some((under, me)) = rack {
        entries.push(wgpu::BindGroupEntry {
            binding: 6,
            resource: wgpu::BindingResource::TextureView(under),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: 7,
            resource: me.as_entire_binding(),
        });
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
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

impl Pipelines {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        source: &str,
    ) -> Result<Self, String> {
        // Without a scope, wgpu treats a shader error as fatal.
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("effect"),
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
        let pipeline = |name, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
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
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let feedback = pipeline("feedback", FEEDBACK_FORMAT);
        let display = pipeline("display", OUTPUT_FORMAT);
        match pollster::block_on(scope.pop()) {
            Some(e) => Err(one_line(&e.to_string())),
            None => Ok(Self { feedback, display }),
        }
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
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        buffers: [&wgpu::Buffer; 4],
        fixed: &Fixed,
        width: u32,
        height: u32,
    ) -> Self {
        let texture = |format, usage| picture(device, width, height, format, usage);
        let views = [(); 2].map(|_| {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST;
            texture(FEEDBACK_FORMAT, usage).create_view(&Default::default())
        });
        let binds =
            [0, 1].map(|i: usize| bind_group(device, layout, buffers, fixed, &views[i], None));
        let padded_row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: padded_row as u64 * height as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let output = texture(OUTPUT_FORMAT, wgpu::TextureUsages::COPY_SRC);
        Self {
            width,
            height,
            views,
            binds,
            current: 0,
            output,
            readback,
            padded_row,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::Effects;
    use crate::panel::Param;

    /// Needs a GPU, or a software Vulkan driver.
    #[test]
    fn broken_shaders_are_reported_and_survivable() {
        let mut r = Renderer::new(16, 16).unwrap();
        for (from, to, want) in [
            ("length(in.uv - 0.5);", "length(in.uv - 0.5;", "line "),
            (
                "let edge = length(in.uv - 0.5);",
                "let edge = in.uv + 1i;",
                "line ",
            ),
            ("fn display", "fn dsplay", "display"),
            ("@binding(3) var smp", "@binding(9) var smp", "binding"),
        ] {
            let source = Effects::built_in().source();
            assert!(source.contains(from));
            let error = r.reload(&source.replace(from, to), true).unwrap_err();
            println!("{error}");
            assert!(error.contains(want) && !error.contains('\n'), "{error}");
        }

        let red = Effects::built_in()
            .source()
            .replace("(1.0 - exp(-1.7 * c)) * vignette", "vec3f(1.0, 0.0, 0.0)");
        r.reload(&red, true).unwrap();
        let (mut pixels, input) = (Vec::new(), Analyser::new());
        r.frame(&Uniforms::zeroed(), &input, &[1.0; 11], &mut pixels)
            .unwrap();
        assert!(pixels.chunks(4).all(|p| p == [255, 0, 0, 255]));
    }

    /// Every effect builds, moves, and survives silence and extreme sliders.
    #[test]
    fn effects_draw_something_at_any_setting() {
        let mut r = Renderer::new(160, 90).unwrap();
        let mut effects = Effects::built_in();
        for _ in 0..effects.names().count() {
            let source = effects.source();
            r.reload(&source, true)
                .unwrap_or_else(|e| panic!("{}", effects.locate(&e)));
            let sliders = crate::panel::parse(&source).unwrap();
            for (setting, pick) in [Param::default_value, Param::lowest, Param::highest]
                .into_iter()
                .enumerate()
            {
                let params: Vec<f32> = sliders.iter().map(pick).collect();
                let mut analyser = Analyser::new();
                let mut samples = vec![0.0; crate::audio::BUFFER];
                let (mut first, mut pixels) = (Vec::new(), Vec::new());
                for i in 0..90 {
                    let (time, dt) = (i as f32 / 60.0, 1.0 / 60.0);
                    crate::audio::demo(time, &mut samples);
                    let l = analyser.update(&samples, dt);
                    let u = Uniforms::new((160, 90), time, dt, l, time, analyser.scroll);
                    r.frame(&u, &analyser, &params, &mut pixels).unwrap();
                    if i == 60 {
                        first = pixels.clone();
                    }
                }
                let lit = pixels
                    .chunks(4)
                    .filter(|p| p[..3].iter().any(|c| *c > 24))
                    .count();
                if setting == 0 {
                    assert!(lit > 1000, "{} is nearly black: {lit}", effects.name());
                }
                assert!(
                    lit > 0 && first != pixels,
                    "{} is black or still",
                    effects.name()
                );
            }
            effects.step(1);
        }
    }
}
