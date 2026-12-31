//! Draws the rack: one pass per component, each reading the one before it.

use std::collections::HashMap;

use anyhow::Result;
use bytemuck::{Pod, Zeroable};

use super::{FEEDBACK_FORMAT, Pipelines, Renderer, Uniforms, picture};
use crate::audio::Analyser;
use crate::panel::MAX_PARAMS;

/// One component in the stack, ready to draw.
pub struct Layer<'a> {
    /// Stays the same while the component is in the stack.
    pub id: u64,
    pub component: &'a str,
    pub amount: f32,
    pub phase: f32,
    pub params: Vec<f32>,
}

/// Room for the components of the next patch.
const SPARE: usize = 6;

/// Another picture that the rack is fading away from.
pub struct Blend<'a> {
    pub from: From<'a>,
    /// How much of it is left, from 1 to 0.
    pub left: f32,
}

pub enum From<'a> {
    Stack(Vec<Layer<'a>>),
    /// The picture as it was in the last frame before this number first came.
    Still(u64),
}

/// The pictures for a fade.
struct Mix {
    /// The last frame, before it was made ready for the screen.
    mixed: wgpu::TextureView,
    still: wgpu::TextureView,
    number: u64,
    /// Whether the last frame was mixed.
    drawn: bool,
}

/// Must match `Me` in component.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Me {
    amount: f32,
    phase: f32,
    unused: [f32; 2],
}

/// What the GPU keeps for each component in the stack.
struct Slot {
    /// Its last two frames: it reads the older one and writes the other.
    views: [wgpu::TextureView; 2],
    current: usize,
    me: wgpu::Buffer,
    params: wgpu::Buffer,
}

pub struct Layers {
    layout: wgpu::BindGroupLayout,
    components: HashMap<String, Pipelines>,
    slots: HashMap<u64, Slot>,
    /// Used before, or made in advance. Getting memory during a fade would make
    /// the picture stutter.
    spare: Vec<Slot>,
    mix: Option<Mix>,
    size: (u32, u32),
    /// Copies the last layer to the screen.
    finish: Pipelines,
    finish_me: wgpu::Buffer,
    /// Puts one picture over another.
    mixer: Pipelines,
    mixer_me: wgpu::Buffer,
    /// What the first component sees underneath.
    black: wgpu::TextureView,
}

impl Layers {
    fn new(r: &Renderer) -> Result<Self> {
        let layout = super::make_layout(&r.device, true);
        let nothing =
            "struct Params { unused: f32 };\nfn part(p: vec2f) -> vec3f { return under(p); }\n";
        let source = crate::rack::complete(nothing);
        let finish = Pipelines::new(&r.device, &layout, &source).map_err(anyhow::Error::msg)?;
        let over =
            "struct Params { unused: f32 };\nfn part(p: vec2f) -> vec3f { return before(p); }\n";
        let source = crate::rack::complete(over);
        let mixer = Pipelines::new(&r.device, &layout, &source).map_err(anyhow::Error::msg)?;
        Ok(Self {
            layout,
            components: HashMap::new(),
            slots: HashMap::new(),
            spare: Vec::new(),
            mix: None,
            size: (0, 0),
            finish,
            finish_me: r.uniform_buffer(size_of::<Me>()),
            mixer,
            mixer_me: r.uniform_buffer(size_of::<Me>()),
            black: picture(
                &r.device,
                1,
                1,
                FEEDBACK_FORMAT,
                wgpu::TextureUsages::TEXTURE_BINDING,
            )
            .create_view(&Default::default()),
        })
    }
}

impl Renderer {
    /// Compiles a component under this name. If that fails, the old version
    /// stays in use and the error says why.
    pub fn load_component(&mut self, name: &str, source: &str) -> Result<(), String> {
        if self.layers.is_none() {
            self.layers = Some(Layers::new(self).map_err(|e| e.to_string())?);
        }
        let layers = self.layers.as_mut().unwrap();
        let pipelines = Pipelines::new(&self.device, &layers.layout, source)?;
        layers.components.insert(name.to_owned(), pipelines);
        // A bad value (NaN) left behind by a broken edit would feed back for ever.
        layers.slots.clear();
        layers.mix = None;
        Ok(())
    }

    /// Runs something with a picture of another size, then puts everything back
    /// as it was. For trying things out unseen.
    pub fn at_size<T>(&mut self, size: (u32, u32), run: impl FnOnce(&mut Self) -> T) -> T {
        let targets = self.new_targets(size.0, size.1);
        let targets = std::mem::replace(&mut self.targets, targets);
        let mine = self.layers.as_mut().map(|l| {
            let spare = std::mem::take(&mut l.spare);
            (std::mem::take(&mut l.slots), spare, l.mix.take())
        });
        let result = run(self);
        self.targets = targets;
        if let (Some(layers), Some((slots, spare, mix))) = (&mut self.layers, mine) {
            layers.slots = slots;
            layers.spare = spare;
            layers.mix = mix;
            layers.size = (self.targets.width, self.targets.height);
        }
        result
    }

    /// Draws one frame of the rack, first layer first, and writes it into
    /// `pixels` as tightly packed RGBA. Load the components before this.
    pub fn frame_layers(
        &mut self,
        uniforms: &Uniforms,
        audio: &Analyser,
        stack: &[Layer],
        pixels: &mut Vec<u8>,
    ) -> Result<()> {
        self.draw_layers(uniforms, audio, stack, None, pixels)
    }

    /// The same, but with some of another picture left over it. Gets ready for
    /// more of these fades, too.
    pub fn frame_rack(
        &mut self,
        uniforms: &Uniforms,
        audio: &Analyser,
        stack: &[Layer],
        blend: Option<Blend>,
        pixels: &mut Vec<u8>,
    ) -> Result<()> {
        let fading = blend.is_some();
        self.draw_layers(uniforms, audio, stack, blend, pixels)?;
        // One at a time, as each takes a moment.
        if let Some(mut layers) = self.layers.take() {
            if layers.mix.is_none() {
                layers.mix = Some(self.new_mix());
            } else if !fading && layers.spare.len() < SPARE {
                layers.spare.push(self.new_slot());
            }
            self.layers = Some(layers);
        }
        Ok(())
    }

    fn draw_layers(
        &mut self,
        uniforms: &Uniforms,
        audio: &Analyser,
        stack: &[Layer],
        blend: Option<Blend>,
        pixels: &mut Vec<u8>,
    ) -> Result<()> {
        self.upload(uniforms, audio);
        let mut layers = match self.layers.take() {
            Some(layers) => layers,
            None => Layers::new(self)?,
        };
        if layers.size != self.size() {
            layers.slots.clear();
            layers.spare.clear();
            layers.mix = None;
            layers.size = self.size();
        }
        let outgoing: &[Layer] = match &blend {
            Some(Blend {
                from: From::Stack(outgoing),
                ..
            }) => outgoing,
            _ => &[],
        };
        let gone = layers
            .slots
            .extract_if(|id, _| !stack.iter().chain(outgoing).any(|l| l.id == *id));
        layers.spare.extend(gone.map(|(_, slot)| slot));
        layers.spare.truncate(SPARE);

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut picture = self.draw_stack(&mut layers, &mut encoder, stack);
        match blend {
            None => {
                if let Some(mix) = &mut layers.mix {
                    mix.drawn = false;
                }
            }
            Some(blend) => {
                let old = match blend.from {
                    From::Stack(old) => Some(self.draw_stack(&mut layers, &mut encoder, &old)),
                    From::Still(number) => layers.mix.as_mut().filter(|m| m.drawn).map(|m| {
                        if m.number != number {
                            m.number = number;
                            std::mem::swap(&mut m.mixed, &mut m.still);
                        }
                        m.still.clone()
                    }),
                };
                // After a resize there is no still, and then the fade is over.
                if let Some(old) = old {
                    let mix = layers.mix.get_or_insert_with(|| self.new_mix());
                    mix.drawn = true;
                    let me = Me {
                        amount: blend.left,
                        phase: 0.0,
                        unused: [0.0; 2],
                    };
                    self.queue
                        .write_buffer(&layers.mixer_me, 0, bytemuck::bytes_of(&me));
                    let bind = self.bind(
                        &layers.layout,
                        &old,
                        &self.params,
                        (&picture, &layers.mixer_me),
                    );
                    super::draw(&mut encoder, &layers.mixer.feedback, &bind, &mix.mixed);
                    picture = mix.mixed.clone();
                }
            }
        }
        let bind = self.bind(
            &layers.layout,
            &picture,
            &self.params,
            (&layers.black, &layers.finish_me),
        );
        let output = self.targets.output.create_view(&Default::default());
        super::draw(&mut encoder, &layers.finish.display, &bind, &output);
        self.layers = Some(layers);
        self.read_back(encoder, pixels)
    }

    /// Draws the layers in turn, and returns the picture they make.
    fn draw_stack(
        &self,
        layers: &mut Layers,
        encoder: &mut wgpu::CommandEncoder,
        stack: &[Layer],
    ) -> wgpu::TextureView {
        let mut below = layers.black.clone();
        for layer in stack {
            let Some(pipelines) = layers.components.get(layer.component) else {
                continue;
            };
            let slot = layers.slots.entry(layer.id).or_insert_with(|| {
                let Some(slot) = layers.spare.pop() else {
                    return self.new_slot();
                };
                // Whatever had it before must not show up in the trails.
                for view in &slot.views {
                    super::clear(encoder, view);
                }
                slot
            });
            let me = Me {
                amount: layer.amount,
                phase: layer.phase,
                unused: [0.0; 2],
            };
            self.queue
                .write_buffer(&slot.me, 0, bytemuck::bytes_of(&me));
            self.queue
                .write_buffer(&slot.params, 0, bytemuck::cast_slice(&layer.params));
            let bind = self.bind(
                &layers.layout,
                &slot.views[slot.current],
                &slot.params,
                (&below, &slot.me),
            );
            slot.current = 1 - slot.current;
            let view = &slot.views[slot.current];
            super::draw(encoder, &pipelines.feedback, &bind, view);
            below = view.clone();
        }
        below
    }

    fn new_picture(&self) -> wgpu::TextureView {
        let (width, height) = self.size();
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        picture(&self.device, width, height, FEEDBACK_FORMAT, usage)
            .create_view(&Default::default())
    }

    fn new_mix(&self) -> Mix {
        Mix {
            mixed: self.new_picture(),
            still: self.new_picture(),
            number: 0,
            drawn: false,
        }
    }

    fn new_slot(&self) -> Slot {
        Slot {
            views: [(); 2].map(|_| self.new_picture()),
            current: 0,
            me: self.uniform_buffer(size_of::<Me>()),
            params: self.uniform_buffer(MAX_PARAMS * 4),
        }
    }

    fn bind(
        &self,
        layout: &wgpu::BindGroupLayout,
        previous: &wgpu::TextureView,
        params: &wgpu::Buffer,
        rack: (&wgpu::TextureView, &wgpu::Buffer),
    ) -> wgpu::BindGroup {
        let buffers = [&self.uniforms, &self.wave, params, &self.spectrum];
        super::bind_group(
            &self.device,
            layout,
            buffers,
            &self.sampler,
            previous,
            Some(rack),
        )
    }

    fn uniform_buffer(&self, size: usize) -> wgpu::Buffer {
        super::make_buffer(&self.device, size, wgpu::BufferUsages::UNIFORM)
    }
}
