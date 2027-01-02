//! Draws the rack: one pass per component, each reading the one before it.

use std::collections::HashMap;

use anyhow::Result;
use bytemuck::{Pod, Zeroable};

use super::history::{History, Moment, Recorder};
use super::{
    DISPLAY, FEEDBACK, FEEDBACK_FORMAT, POINTS, Renderer, Targets, Uniforms, compile, picture,
};
use crate::audio::Analyser;
use crate::slider::MAX_PARAMS;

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

/// How many fades can go on at once.
pub const MAX_FADES: usize = 12;

/// An earlier patch, which the rack is fading away from.
pub struct Blend<'a> {
    pub stack: Vec<Layer<'a>>,
    /// Otherwise the last picture of its last layer stays as it is.
    pub plays: bool,
    /// How much is left of it and all before it, from 1 to 0, once the next one
    /// is over it.
    pub left: f32,
    /// Whether its light goes behind the next one, which is then there in full.
    pub ghost: bool,
}

/// What there is of the earlier patches together, as in `Blend`.
struct Old {
    view: wgpu::TextureView,
    left: f32,
    ghost: bool,
}

/// Must match `Me` in common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct Me {
    amount: f32,
    phase: f32,
    past: Moment,
    unused: [f32; 2],
}

/// What the GPU keeps for each component in the stack.
struct Slot {
    /// Its last two frames: it reads the older one and writes the other.
    views: [wgpu::TextureView; 2],
    current: usize,
    me: wgpu::Buffer,
    params: wgpu::Buffer,
    /// What it saw underneath, if it wants to know that.
    history: Option<History>,
}

/// A component, ready for use.
struct Compiled {
    whole: wgpu::RenderPipeline,
    /// For one that has points, with how many there are.
    points: Option<(wgpu::RenderPipeline, u32)>,
    remembers: bool,
}

pub struct Layers {
    layout: wgpu::BindGroupLayout,
    components: HashMap<String, Compiled>,
    slots: HashMap<u64, Slot>,
    /// Used before, or made in advance. Getting memory during a fade would make
    /// the picture stutter.
    spare: Vec<Slot>,
    /// Fades go back and forth between these.
    mix: Option<[wgpu::TextureView; 2]>,
    size: (u32, u32),
    /// Copies the last layer to the screen.
    finish: wgpu::RenderPipeline,
    finish_me: wgpu::Buffer,
    /// Puts one picture over another.
    mixer: wgpu::RenderPipeline,
    mixer_me: [wgpu::Buffer; MAX_FADES],
    /// Copies a picture to one of another shape. Its only slider is the shape of
    /// the old one.
    resizer: wgpu::RenderPipeline,
    resizer_me: wgpu::Buffer,
    resizer_params: wgpu::Buffer,
    /// For the first two, which have no sliders.
    no_params: wgpu::Buffer,
    /// What the first component sees underneath.
    black: wgpu::TextureView,
    recorder: Recorder,
}

impl Layers {
    fn new(r: &Renderer) -> Result<Self> {
        let layout = super::make_layout(&r.device);
        let compile = |part: &str, pass| {
            let source = format!(
                "struct Params {{ aspect: f32 }};\nfn part(p: vec2f) -> vec3f {{ return {part}; }}\n"
            );
            let source = crate::rack::complete(&source);
            compile(&r.device, &layout, &source, pass).map_err(anyhow::Error::msg)
        };
        let finish = compile("under(p)", &DISPLAY)?;
        // With a phase, it is a ghost: never brighter than the two already are.
        let mix = "select(before(p), max(under(p), before(p) * me.phase), me.phase > 0.0)";
        let mixer = compile(mix, &FEEDBACK)?;
        let old =
            "textureSampleLevel(previous, smp, p / vec2f(params.aspect, 1.0) * 0.5 + 0.5, 0.0).rgb";
        let resizer = compile(old, &FEEDBACK)?;
        let recorder_me = r.uniform_buffer(size_of::<Me>());
        let whole = Me {
            amount: 1.0,
            ..Default::default()
        };
        r.queue
            .write_buffer(&recorder_me, 0, bytemuck::bytes_of(&whole));
        let recorder = Recorder::new(r, &layout, recorder_me)?;
        Ok(Self {
            layout,
            recorder,
            components: HashMap::new(),
            slots: HashMap::new(),
            spare: Vec::new(),
            mix: None,
            size: (0, 0),
            finish,
            finish_me: r.uniform_buffer(size_of::<Me>()),
            mixer,
            mixer_me: std::array::from_fn(|_| r.uniform_buffer(size_of::<Me>())),
            resizer,
            resizer_me: r.uniform_buffer(size_of::<Me>()),
            resizer_params: r.uniform_buffer(size_of::<f32>()),
            no_params: r.uniform_buffer(size_of::<f32>()),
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

/// Too many would make the picture stutter.
const MAX_POINTS: u32 = 100_000;

/// How many points a component has, as its source says.
fn count_points(source: &str) -> Result<u32, String> {
    source
        .lines()
        .find_map(|l| l.strip_prefix("const POINTS: i32 = ")?.split(';').next())
        .and_then(|n| n.parse().ok())
        .filter(|n| *n <= MAX_POINTS)
        .ok_or_else(|| format!("point() needs `const POINTS: i32 = n;`, up to {MAX_POINTS}"))
}

impl Renderer {
    /// Compiles a component under this name. If that fails, the old version
    /// stays in use and the error says why.
    pub fn load_component(&mut self, name: &str, source: &str) -> Result<(), String> {
        if self.layers.is_none() {
            self.layers = Some(Layers::new(self).map_err(|e| e.to_string())?);
        }
        let layers = self.layers.as_mut().unwrap();
        let compile = |pass| compile(&self.device, &layers.layout, source, pass);
        let whole = compile(&FEEDBACK)?;
        // It is in points.wgsl, which comes along only if there are some.
        let points = match source.contains("fn place(") {
            true => Some((compile(&POINTS)?, count_points(source)?)),
            false => None,
        };
        let compiled = Compiled {
            whole,
            points,
            remembers: source.contains("fn earlier("),
        };
        layers.components.insert(name.to_owned(), compiled);
        // A bad value (NaN) left behind by a broken edit would feed back for ever.
        layers.slots.clear();
        layers.mix = None;
        layers.recorder.take_spare();
        Ok(())
    }

    /// Runs something with a picture of another size, then puts everything back
    /// as it was. For trying things out unseen.
    pub fn at_size<T>(&mut self, size: (u32, u32), run: impl FnOnce(&mut Self) -> T) -> T {
        let targets = Targets::new(&self.device, size.0, size.1);
        let targets = std::mem::replace(&mut self.targets, targets);
        let mine = self.layers.as_mut().map(|l| {
            let spare = std::mem::take(&mut l.spare);
            let history = l.recorder.take_spare();
            (std::mem::take(&mut l.slots), spare, l.mix.take(), history)
        });
        let result = run(self);
        self.targets = targets;
        if let (Some(layers), Some((slots, spare, mix, history))) = (&mut self.layers, mine) {
            layers.slots = slots;
            layers.spare = spare;
            layers.mix = mix;
            layers.recorder.give_back(history);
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
        self.draw_layers(uniforms, audio, stack, Vec::new(), pixels)
    }

    /// The same, but with something left of earlier patches, oldest first. Gets
    /// ready for more of these fades, too.
    pub fn frame_rack(
        &mut self,
        uniforms: &Uniforms,
        audio: &Analyser,
        stack: &[Layer],
        blend: Vec<Blend>,
        pixels: &mut Vec<u8>,
    ) -> Result<()> {
        let fading = !blend.is_empty();
        self.draw_layers(uniforms, audio, stack, blend, pixels)?;
        // One at a time, as each takes a moment.
        if let Some(mut layers) = self.layers.take() {
            if layers.mix.is_none() {
                layers.mix = Some([(); 2].map(|_| self.new_picture()));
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
        blend: Vec<Blend>,
        pixels: &mut Vec<u8>,
    ) -> Result<()> {
        self.upload(uniforms, audio);
        let mut layers = match self.layers.take() {
            Some(layers) => layers,
            None => Layers::new(self)?,
        };
        let outgoing = blend.iter().flat_map(|b| &b.stack);
        let shown: Vec<u64> = stack.iter().chain(outgoing).map(|l| l.id).collect();
        let gone = layers.slots.extract_if(|id, _| !shown.contains(id));
        for (_, mut slot) in gone {
            layers.recorder.give_back(slot.history.take());
            layers.spare.push(slot);
        }
        layers.recorder.tidy();
        layers.spare.truncate(SPARE);

        let mut encoder = self.device.create_command_encoder(&Default::default());
        if layers.size != self.size() {
            self.resize_layers(&mut layers, &mut encoder);
        }
        // What there is to see so far, and how much of it the next one leaves.
        let mut old: Option<Old> = None;
        let mut fades = 0;
        for blend in &blend {
            let view = match (blend.plays, blend.stack.last()) {
                (true, _) | (_, None) => {
                    self.draw_stack(&mut layers, &mut encoder, &blend.stack, uniforms.dt)
                }
                (false, Some(last)) => match layers.slots.get(&last.id) {
                    Some(slot) => slot.views[slot.current].clone(),
                    None => continue, // lost when a component was compiled again
                },
            };
            let view = self.mix(&mut layers, &mut encoder, view, old, &mut fades);
            old = Some(Old {
                view,
                left: blend.left,
                ghost: blend.ghost,
            });
        }
        let picture = self.draw_stack(&mut layers, &mut encoder, stack, uniforms.dt);
        let picture = self.mix(&mut layers, &mut encoder, picture, old, &mut fades);
        let bind = self.bind(
            &layers.layout,
            &picture,
            &layers.no_params,
            (&layers.black, &layers.finish_me),
        );
        let output = self.targets.output.create_view(&Default::default());
        super::draw(&mut encoder, &layers.finish, &bind, &output);
        self.layers = Some(layers);
        self.read_back(encoder, pixels)
    }

    /// Carries the last frames over to the new size, so that trails go on.
    fn resize_layers(&self, layers: &mut Layers, encoder: &mut wgpu::CommandEncoder) {
        let (width, height) = std::mem::replace(&mut layers.size, self.size());
        layers.spare.clear();
        layers.mix = None;
        let me = Me {
            amount: 1.0,
            phase: 0.0,
            ..Default::default()
        };
        let aspect = width as f32 / height.max(1) as f32;
        self.queue
            .write_buffer(&layers.resizer_me, 0, bytemuck::bytes_of(&me));
        self.queue
            .write_buffer(&layers.resizer_params, 0, bytemuck::bytes_of(&aspect));
        for slot in layers.slots.values_mut() {
            let views = [(); 2].map(|_| self.new_picture());
            let bind = self.bind(
                &layers.layout,
                &slot.views[slot.current],
                &layers.resizer_params,
                (&layers.black, &layers.resizer_me),
            );
            super::draw(encoder, &layers.resizer, &bind, &views[0]);
            slot.views = views;
            slot.current = 0;
            slot.history = slot.history.take().filter(|h| h.suits(self.size()));
        }
    }

    /// Leaves some of an old picture over a new one.
    fn mix(
        &self,
        layers: &mut Layers,
        encoder: &mut wgpu::CommandEncoder,
        new: wgpu::TextureView,
        old: Option<Old>,
        fades: &mut usize,
    ) -> wgpu::TextureView {
        let Some(Old { view, left, ghost }) = old else {
            return new;
        };
        let Some(me) = layers.mixer_me.get(*fades) else {
            return new;
        };
        let amount = Me {
            amount: if ghost { 1.0 } else { left },
            phase: if ghost { left } else { 0.0 },
            ..Default::default()
        };
        self.queue.write_buffer(me, 0, bytemuck::bytes_of(&amount));
        let pictures = layers
            .mix
            .get_or_insert_with(|| [(); 2].map(|_| self.new_picture()));
        let into = &pictures[*fades % 2]; // `old` may be the other
        *fades += 1;
        let bind = self.bind(&layers.layout, &view, &layers.no_params, (&new, me));
        super::draw(encoder, &layers.mixer, &bind, into);
        into.clone()
    }

    /// Draws the layers in turn, and returns the picture they make.
    fn draw_stack(
        &self,
        layers: &mut Layers,
        encoder: &mut wgpu::CommandEncoder,
        stack: &[Layer],
        dt: f32,
    ) -> wgpu::TextureView {
        let mut below = layers.black.clone();
        for layer in stack {
            let Some(component) = layers.components.get(layer.component) else {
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
            if component.remembers && slot.history.is_none() {
                slot.history = layers.recorder.history(self);
            }
            let mut past = Moment::default();
            if let Some(history) = &mut slot.history {
                let recorder = &layers.recorder;
                let inputs = (&below, &recorder.me);
                let bind = self.bind(&layers.layout, &layers.black, &history.params, inputs);
                if let Some(into) = history.next(dt) {
                    super::draw(encoder, &recorder.pipeline, &bind, into);
                }
                past = history.moment();
            }
            let me = Me {
                amount: layer.amount,
                phase: layer.phase,
                past,
                ..Default::default()
            };
            self.queue
                .write_buffer(&slot.me, 0, bytemuck::bytes_of(&me));
            self.queue
                .write_buffer(&slot.params, 0, bytemuck::cast_slice(&layer.params));
            let bind = self.bind_with(
                &layers.layout,
                &slot.views[slot.current],
                &slot.params,
                (&below, &slot.me),
                slot.history.as_ref().map_or(&self.no_history, |h| &h.all),
            );
            slot.current = 1 - slot.current;
            let view = &slot.views[slot.current];
            let mut pass = super::draw(encoder, &component.whole, &bind, view);
            if let Some((pipeline, count)) = &component.points {
                pass.set_pipeline(pipeline);
                pass.draw(0..4, 0..*count);
            }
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

    fn new_slot(&self) -> Slot {
        Slot {
            views: [(); 2].map(|_| self.new_picture()),
            current: 0,
            me: self.uniform_buffer(size_of::<Me>()),
            params: self.uniform_buffer(MAX_PARAMS * 4),
            history: None,
        }
    }

    /// Gives a shader its inputs, in the order of the bindings in common.wgsl.
    fn bind(
        &self,
        layout: &wgpu::BindGroupLayout,
        previous: &wgpu::TextureView,
        params: &wgpu::Buffer,
        (under, me): (&wgpu::TextureView, &wgpu::Buffer),
    ) -> wgpu::BindGroup {
        self.bind_with(layout, previous, params, (under, me), &self.no_history)
    }

    /// The same, for one that has a history.
    fn bind_with(
        &self,
        layout: &wgpu::BindGroupLayout,
        previous: &wgpu::TextureView,
        params: &wgpu::Buffer,
        (under, me): (&wgpu::TextureView, &wgpu::Buffer),
        history: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let inputs = [
            self.uniforms.as_entire_binding(),
            self.wave.as_entire_binding(),
            wgpu::BindingResource::TextureView(previous),
            wgpu::BindingResource::Sampler(&self.sampler),
            params.as_entire_binding(),
            self.spectrum.as_entire_binding(),
            wgpu::BindingResource::TextureView(under),
            me.as_entire_binding(),
            wgpu::BindingResource::TextureView(&self.glyphs),
            wgpu::BindingResource::TextureView(history),
        ];
        let entries: Vec<_> = (0..)
            .zip(inputs)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &entries,
        })
    }

    fn uniform_buffer(&self, size: usize) -> wgpu::Buffer {
        super::make_buffer(&self.device, size, wgpu::BufferUsages::UNIFORM)
    }
}
