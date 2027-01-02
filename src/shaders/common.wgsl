// Shared by all the components. Each one is two files in components/: a shader, such
// as cube.wgsl, and cube.toml beside it, with its title, its kind and its sliders:
//
//   title = "Cube"
//   kind = "source"                    or "operator"
//   about = "a spinning cube"
//
//   [sliders]
//   glow = { label = "Glow", range = [0, 5], step = 0.1, value = 1 }
//
// The shader provides:
//
//   fn part(p: vec2f) -> vec3f         the picture after this component
//
// `p` has 0 in the middle, y from -1 (top) to 1 (bottom), and x in the same scale.
//
// A source returns under(p) plus some light of its own. An operator returns
// under() at some other point, or in other colours. Fading in and out is done
// here. before(p) is this component's own last frame, for trails. earlier(p, seconds)
// is under(p) up to two seconds ago. It takes a lot of memory, which a component gets
// only if it calls that.
//
// A component can also draw a great many small things, over what part() gives:
//
//   const POINTS: i32 = 9000;          how many
//   fn point(i: i32) -> Point          where one is, as in points.wgsl
//   fn shape(q: vec2f) -> f32          how much of it is at q, from 0 to 1
//
// `q` goes from -1 to 1, with x towards its front. Nothing is kept from one frame to
// the next, so work out everything from `i` and the time. Ones without a size are
// left out.
//
// Each slider is a number here, such as `params.glow`, and appears in the sidebar as
// soon as you save both files. One can start out connected to the music. The number is
// how much is added to its value when the signal is at its highest:
//
//   zoom = { label = "Zoom", range = [0, 3], step = 0.1, value = 1, follows = { bass = 0.6 } }
//
// The signals are bass, mid, treble, beat, hit and drop, and the clocks pulse, bar, wave
// and slow. It can follow one of each. Patches keep the strength in tenths of the range.
//
// A slider called `speed` is special: `me.phase` moves on by that much each
// second, so it stays smooth while the music moves the slider.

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
    scroll: f32, // 0 to 1: how far the spectrum history is to its next row
    beats: f32,  // how many beats so far
    // Beats by the tempo, going on smoothly, also in between and when there are none.
    // It starts again after 960, so count in parts of that.
    clock: f32,
    drop: f32,   // 1 when the music drops, then decays slowly
    drops: f32,  // how many drops so far
    unused1: f32,
    unused2: f32,
    unused3: f32,
};

struct Me {
    amount: f32,
    phase: f32,
    // For history.wgsl: the place of the newest picture, how many there are, how many
    // are kept each second, and the age of the newest.
    newest: f32,
    kept: f32,
    rate: f32,
    age: f32,
    unused1: f32,
    unused2: f32,
};

// Browsers without WebGPU have only uniforms. Those come in fours, so read these two
// with wave() and spectrum().
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<uniform> samples: array<vec4f, WAVE / 4>;
@group(0) @binding(2) var previous: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;
@group(0) @binding(4) var<uniform> params: Params;
@group(0) @binding(5) var<uniform> bands: array<vec4f, BANDS * HISTORY / 4>;
@group(0) @binding(6) var underneath: texture_2d<f32>;
@group(0) @binding(7) var<uniform> me: Me;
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

// Draws the component.
@fragment
fn feedback(in: Varying) -> @location(0) vec4f {
    let p = (in.uv * 2.0 - 1.0) * aspect();
    let c = mix(under(p), part(p), me.amount);
    return vec4f(clamp(c, vec3f(0.0), vec3f(8.0)), 1.0);
}

// Makes the finished picture ready for the screen.
@fragment
fn display(in: Varying) -> @location(0) vec4f {
    let c = before((in.uv * 2.0 - 1.0) * aspect());
    let edge = length(in.uv - 0.5);
    let vignette = 1.0 - 0.6 * edge * edge;
    return vec4f((1.0 - exp(-1.7 * c)) * vignette, 1.0);
}

fn aspect() -> vec2f {
    return vec2f(u.resolution.x / u.resolution.y, 1.0);
}

// The picture so far, from the components above this one in the list. Sources
// come before all the operators.
fn under(p: vec2f) -> vec3f {
    return textureSampleLevel(underneath, smp, p / aspect() * 0.5 + 0.5, 0.0).rgb;
}

// This component's last frame at a point.
fn before(p: vec2f) -> vec3f {
    return textureSampleLevel(previous, smp, p / aspect() * 0.5 + 0.5, 0.0).rgb;
}

// Seconds since the last beat, up to about 1.8. `beat` fades at a known rate, which
// tells how long ago it was.
fn since_beat() -> f32 {
    return -log(max(u.beat, 0.0001)) / 5.0;
}

// The same for the last drop, up to about 7.7.
fn since_drop() -> f32 {
    return -log(max(u.drop, 0.0001)) / 1.2;
}

// How lit a line is at distance `d` from its middle; never thinner than a pixel.
fn stroke(d: f32, width: f32) -> f32 {
    let pixel = 2.0 / u.resolution.y;
    let half = max(width * 0.5, pixel * 0.6);
    return 1.0 - smoothstep(half - pixel * 0.5, half + pixel, d);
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

// For flying through a space: x is to the right, y down and z ahead, as on the
// screen. All who use this steer alike.
struct Camera {
    eye: vec3f,
    right: vec3f,
    down: vec3f,
    ahead: vec3f,
};

const FOCAL: f32 = 1.1; // how much it zooms in
// The way ahead repeats after this far. So must anything else along it.
const LOOP: f32 = 120.0;

// How far along the loop it is after flying this far.
fn journey(far: f32) -> f32 {
    return far - LOOP * floor(far / LOOP);
}

// Where the middle of the way is: about -1.5 to 1.5 both ways.
fn course(z: f32) -> vec2f {
    let a = z * 2.0 * PI / LOOP;
    return vec2f(sin(a * 4.0) + 0.5 * sin(a * 3.0 + 1.0), 0.8 * cos(a * 3.0) + 0.4 * sin(a * 6.0));
}

// A camera on its way, where `bend` says how far the course goes to the side and up
// or down. It leans into the curves by `bank`, from 0 to 1.
fn flying(z: f32, bend: vec2f, bank: f32) -> Camera {
    const LOOK: f32 = 3.0;
    let here = course(z);
    let there = course(z + LOOK);
    let ahead = normalize(vec3f((there - here) * bend, LOOK));
    let level = normalize(vec3f(ahead.z, 0.0, -ahead.x));
    let curve = (there.x - 2.0 * here.x + course(z - LOOK).x) * bend.x;
    let lean = clamp(curve * bank, -1.2, 1.2);
    let right = level * cos(lean) + cross(ahead, level) * sin(lean);
    return Camera(vec3f(here * bend, z), right, cross(ahead, right), ahead);
}

// The direction in which a point on the screen lies.
fn ray_through(p: vec2f, c: Camera) -> vec3f {
    return normalize(c.ahead * FOCAL + c.right * p.x + c.down * p.y);
}

fn palette(t: f32) -> vec3f {
    return 0.5 + 0.5 * cos(2.0 * PI * (t + vec3f(0.0, 0.33, 0.67)));
}

fn hash(p: vec2f) -> f32 {
    var q = fract(p * vec2f(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

// From whole numbers, for when `hash` would show a pattern.
fn scatter(p: vec3i) -> f32 {
    var h = bitcast<vec3u>(p) * vec3u(1597334677u, 3812015801u, 2798796415u);
    var n = h.x ^ h.y ^ h.z;
    n = (n ^ (n >> 15u)) * 2246822519u;
    n = (n ^ (n >> 13u)) * 3266489917u;
    return f32((n ^ (n >> 16u)) >> 8u) / 16777216.0;
}

// Smooth hills and valleys from 0 to 1, about one to each step of 1.
fn noise(p: vec3f) -> f32 {
    let cell = vec3i(floor(p));
    let at = fract(p);
    let t = at * at * at * (at * (at * 6.0 - 15.0) + 10.0);
    let x = vec2i(0, 1);
    let near = mix(
        mix(scatter(cell), scatter(cell + x.yxx), t.x),
        mix(scatter(cell + x.xyx), scatter(cell + x.yyx), t.x), t.y);
    let far = mix(
        mix(scatter(cell + x.xxy), scatter(cell + x.yxy), t.x),
        mix(scatter(cell + x.xyy), scatter(cell + x.yyy), t.x), t.y);
    return mix(near, far, t.z);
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

fn sample_at(i: i32) -> f32 {
    return samples[i / 4][i % 4];
}

fn band_at(i: i32) -> f32 {
    return bands[i / 4][i % 4];
}

// The waveform, x from 0 to 1. Roughly -1 to 1.
fn wave(x: f32) -> f32 {
    let f = clamp(x, 0.0, 1.0) * f32(WAVE - 1);
    let i = i32(f);
    return mix(sample_at(i), sample_at(min(i + 1, WAVE - 1)), fract(f));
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
    let next = start + min(i + 1, BANDS - 1);
    return mix(band_at(start + i), band_at(next), smoothstep(0.0, 1.0, fract(f)));
}

// How loud a pitch was so many seconds ago, up to about 2.8, without steps. With a
// distance over a speed as the time, every beat becomes a ring that travels out.
fn echo(x: f32, seconds: f32) -> f32 {
    let row = seconds / 0.06 - u.scroll + 1.0; // the first row is still filling
    if row < 1.0 {
        return mix(spectrum(x, 0), spectrum(x, 1), seconds / 0.06 / max(u.scroll, 0.001));
    }
    return mix(spectrum(x, i32(row)), spectrum(x, i32(row) + 1), fract(row));
}

// How bright a colour looks.
fn bright(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}
