// Shockwave (source): a ring that bursts outwards on every beat.

struct Params {
    pace: f32,   // slider: Pace, 0.2 to 6, step 0.1, default 2
    width: f32,  // slider: Thickness, 0.005 to 0.3, step 0.005, default 0.05
    linger: f32, // slider: Lasts, 0.1 to 1.5, step 0.05, default 0.5
    rough: f32,  // slider: Roughness, 0 to 1, step 0.05, default 0.25
    x: f32,      // slider: Left/right, -1.5 to 1.5, step 0.05, default 0
    y: f32,      // slider: Up/down, -1 to 1, step 0.05, default 0
    glow: f32,   // slider: Glow, 0 to 2, step 0.1, default 0.8
    hue: f32,    // slider: Colour, 0 to 1, step 0.01, default 0.5
};

fn part(p: vec2f) -> vec3f {
    let q = p - vec2f(params.x, -params.y);
    // `beat` fades at a known rate, which tells how long ago the beat was.
    let ago = -log(max(u.beat, 0.0001)) / 5.0;
    let strength = exp(-ago / params.linger) * (1.0 - smoothstep(1.3, 1.8, ago));
    let r = length(q);
    let edge = ago * params.pace + params.rough * 0.25 * ring_wave(turn_of(q));
    let d = abs(r - edge);
    // Inside the ring the glow is longer, like a wake.
    let wake = exp(-d * select(20.0, 5.0, r < edge));
    let light = stroke(d, params.width) * 1.4 + params.glow * 0.5 * wake;
    return under(p) + palette(params.hue + r * 0.12) * light * strength;
}
