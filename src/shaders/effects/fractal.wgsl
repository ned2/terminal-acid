// Fractal: a Julia set that morphs as it travels and jumps with the beat.

struct Params {
    speed: f32,  // slider: Morph speed, 0 to 5, step 0.1, default 1
    zoom: f32,   // slider: Zoom, 0.4 to 6, step 0.1, default 1
    shape: f32,  // slider: Shape, 0.65 to 0.9, step 0.005, default 0.77
    jump: f32,   // slider: Beat jump, 0 to 4, step 0.1, default 1
    turn: f32,   // slider: Turning, -2 to 2, step 0.1, default 0.3
    bands: f32,  // slider: Colour bands, 0.2 to 6, step 0.1, default 2.4
    heart: f32,  // slider: Inner glow, 0 to 4, step 0.1, default 1.2
    trails: f32, // slider: Trail length, 0.02 to 1.5, step 0.02, default 0.06
};

fn draw(uv: vec2f, p: vec2f) -> vec3f {
    let around = u.travel * 0.12 + 2.0;
    let c = (params.shape + params.jump * 0.025 * u.beat) * vec2f(cos(around), sin(around));
    var z = rotate(p, u.time * params.turn * 0.3) * 1.35 / (params.zoom * (1.0 + 0.04 * u.bass));

    var trap = 1e3; // how close the path came to the middle
    var steps = -1.0;
    for (var i = 0; i < 90; i++) {
        z = vec2f(z.x * z.x - z.y * z.y, 2.0 * z.x * z.y) + c;
        let m = dot(z, z);
        trap = min(trap, m);
        if m > 64.0 {
            steps = f32(i) + 1.0 - log2(log2(m) * 0.5); // smooth, not stepped
            break;
        }
    }

    var color = palette(sqrt(trap) * 1.5 + u.time * 0.05) * exp(-trap * 6.0) * params.heart * (0.4 + 0.6 * u.bass);
    if steps >= 0.0 {
        let t = max(steps, 0.0);
        // Pitches ripple outward through the colour bands.
        let level = spectrum(fract(t * 0.035), 0);
        let ink = palette(0.2 + t * 0.035 * params.bands - u.time * 0.08);
        color = ink * (1.0 - exp(-t * 0.14)) * (0.55 + 1.5 * level) + 0.35 * color;
    }
    return mix(color, before(p * 0.99), fade(params.trails));
}

fn look(uv: vec2f, p: vec2f) -> vec3f {
    return before(p);
}
