// Shared by every effect. Each file in effects/ is one effect and provides:
//
//   struct Params { ... }                       its sliders (see below)
//   fn draw(uv: vec2f, p: vec2f) -> vec3f       the next frame; read the last
//                                               one with before()
//   fn look(uv: vec2f, p: vec2f) -> vec3f       how that is shown on screen,
//                                               without feeding back
//
// `uv` runs from 0 to 1. `p` has 0 in the middle, y from -1 (top) to 1 (bottom),
// and x in the same scale.
//
// Sliders look like this, and appear in the sidebar as soon as you save:
//   glow: f32, // slider: Glow, 0 to 5, step 0.1, default 1
// Three names are special, and set how `u.travel` moves on:
//   speed   scales all of it
//   drift   how fast it moves steadily (1 if there is no such slider)
//   surge   how far each beat throws it forward (0 if there isn't)

const WAVE: i32 = 512;     // must match WAVE_POINTS in audio.rs
const BANDS: i32 = 64;     // must match SPECTRUM_BANDS
const HISTORY: i32 = 48;   // must match SPECTRUM_HISTORY
const PI: f32 = 3.14159265;

struct Uniforms {
    resolution: vec2f,
    time: f32,
    dt: f32,
    // Audio levels: 1.0 is the recent average, 3.0 the maximum.
    bass: f32,
    mid: f32,
    treble: f32,
    beat: f32,   // 1 on a beat, then decays
    travel: f32, // distance travelled, steered by the sliders named above
    scroll: f32, // 0 to 1: how far the spectrum history is to its next row
    beats: f32,  // how many beats so far
    unused: f32,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> samples: array<f32, WAVE>;
@group(0) @binding(2) var previous: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;
@group(0) @binding(4) var<uniform> params: Params;
@group(0) @binding(5) var<storage, read> bands: array<f32, BANDS * HISTORY>;
@group(0) @binding(8) var glyph_sheet: texture_2d<f32>;

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn fullscreen(@builtin(vertex_index) i: u32) -> Varying {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Varying(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

@fragment
fn feedback(in: Varying) -> @location(0) vec4f {
    let p = (in.uv * 2.0 - 1.0) * aspect();
    return vec4f(clamp(draw(in.uv, p), vec3f(0.0), vec3f(8.0)), 1.0);
}

@fragment
fn display(in: Varying) -> @location(0) vec4f {
    let c = max(look(in.uv, (in.uv * 2.0 - 1.0) * aspect()), vec3f(0.0));
    let edge = length(in.uv - 0.5);
    let vignette = 1.0 - 0.6 * edge * edge;
    return vec4f((1.0 - exp(-1.7 * c)) * vignette, 1.0);
}

fn aspect() -> vec2f {
    return vec2f(u.resolution.x / u.resolution.y, 1.0);
}

// The previous frame at a point.
fn before(p: vec2f) -> vec3f {
    return textureSampleLevel(previous, smp, p / aspect() * 0.5 + 0.5, 0.0).rgb;
}

// Multiply by this each frame to halve something every `seconds`.
fn fade(seconds: f32) -> f32 {
    return pow(0.5, u.dt / seconds);
}

fn rotate(p: vec2f, a: f32) -> vec2f {
    let c = cos(a);
    let s = sin(a);
    return vec2f(c * p.x - s * p.y, s * p.x + c * p.y);
}

// The direction of a point from the middle, from 0 to 1.
fn turn_of(p: vec2f) -> f32 {
    return atan2(p.y, p.x) / (2.0 * PI) + 0.5;
}

fn palette(t: f32) -> vec3f {
    return 0.5 + 0.5 * cos(2.0 * PI * (t + vec3f(0.0, 0.33, 0.67)));
}

fn hash(p: vec2f) -> f32 {
    var q = fract(p * vec2f(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

// Symbols, in sets of 32: runes, alchemy and planets, hieroglyphs, cuneiform,
// geometry and maths, and the terminal's own. These must match tools/glyphs.py,
// which makes the picture that holds them.
const SYMBOLS: i32 = 192;
const SYMBOLS_IN_SET: i32 = 32;

// How far `at` is from the edge of a symbol: negative inside it. The symbol is
// about 1.5 wide or high, with its middle at 0. Mixing two symbols melts one into
// the other.
fn glyph(which: i32, at: vec2f) -> f32 {
    let inside = clamp(at, vec2f(-0.989), vec2f(0.989)); // not into the next one
    let cell = vec2f(f32(which % 16), f32(which / 16));
    let uv = (cell + inside * 0.5 + 0.5) / vec2f(16.0, 12.0);
    return textureSampleLevel(glyph_sheet, smp, uv, 0.0).r - 0.5 + length(at - inside);
}

// The waveform, x from 0 to 1. Roughly -1 to 1.
fn wave(x: f32) -> f32 {
    let f = clamp(x, 0.0, 1.0) * f32(WAVE - 1);
    let i = i32(f);
    return mix(samples[i], samples[min(i + 1, WAVE - 1)], fract(f));
}

// The wave wrapped round a circle, crossfaded so that the ends meet.
fn ring_wave(turn: f32) -> f32 {
    let here = wave(0.1 + 0.9 * turn);
    let wrapped = wave(0.1 + 0.9 * (turn - 1.0));
    return mix(here, wrapped, smoothstep(0.9, 1.0, turn));
}

// Loudness by pitch, 0 to 1: x from 0 (low) to 1 (high). Row 0 is now, and
// higher rows are longer ago.
fn spectrum(x: f32, row: i32) -> f32 {
    let f = clamp(x, 0.0, 1.0) * f32(BANDS - 1);
    let i = i32(f);
    let start = clamp(row, 0, HISTORY - 1) * BANDS;
    return mix(bands[start + i], bands[start + min(i + 1, BANDS - 1)], smoothstep(0.0, 1.0, fract(f)));
}
