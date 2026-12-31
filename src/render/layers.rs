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
    size: (u32, u32),
    /// Copies the last layer to the screen.
    finish: Pipelines,
    finish_me: wgpu::Buffer,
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
        Ok(Self {
            layout,
            components: HashMap::new(),
            slots: HashMap::new(),
            size: (0, 0),
            finish,
            finish_me: r.uniform_buffer(size_of::<Me>()),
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
        Ok(())
    }

    /// Runs something with a picture of another size, then puts everything back
    /// as it was. For trying things out unseen.
    pub fn at_size<T>(&mut self, size: (u32, u32), run: impl FnOnce(&mut Self) -> T) -> T {
        let targets = self.new_targets(size.0, size.1);
        let targets = std::mem::replace(&mut self.targets, targets);
        let slots = self.layers.as_mut().map(|l| std::mem::take(&mut l.slots));
        let result = run(self);
        self.targets = targets;
        if let (Some(layers), Some(slots)) = (&mut self.layers, slots) {
            layers.slots = slots;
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
        self.upload(uniforms, audio);
        let mut layers = match self.layers.take() {
            Some(layers) => layers,
            None => Layers::new(self)?,
        };
        if layers.size != self.size() {
            layers.slots.clear();
            layers.size = self.size();
        }
        layers
            .slots
            .retain(|id, _| stack.iter().any(|l| l.id == *id));

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut below = layers.black.clone();
        for layer in stack {
            let Some(pipelines) = layers.components.get(layer.component) else {
                continue;
            };
            let slot = layers
                .slots
                .entry(layer.id)
                .or_insert_with(|| self.new_slot());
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
            super::draw(&mut encoder, &pipelines.feedback, &bind, view);
            below = view.clone();
        }
        let bind = self.bind(
            &layers.layout,
            &below,
            &self.params,
            (&layers.black, &layers.finish_me),
        );
        let output = self.targets.output.create_view(&Default::default());
        super::draw(&mut encoder, &layers.finish.display, &bind, &output);
        self.layers = Some(layers);
        self.read_back(encoder, pixels)
    }

    fn new_slot(&self) -> Slot {
        let (width, height) = self.size();
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        Slot {
            views: [(); 2].map(|_| {
                picture(&self.device, width, height, FEEDBACK_FORMAT, usage)
                    .create_view(&Default::default())
            }),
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
