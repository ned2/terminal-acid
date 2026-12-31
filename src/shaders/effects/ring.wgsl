// Ring: the waveform as a glowing loop that melts outward.

struct Params {
    trails: f32,       // slider: Trail length, 0.05 to 3, step 0.05, default 0.5
    zoom: f32,         // slider: Zoom, 0 to 4, step 0.1, default 1
    kick: f32,         // slider: Beat kick, 0 to 6, step 0.1, default 1
    swirl: f32,        // slider: Swirl, 0 to 6, step 0.1, default 1
    ripple: f32,       // slider: Ripple, 0 to 6, step 0.1, default 1
    ripple_scale: f32, // slider: Ripple detail, 0.2 to 4, step 0.1, default 1
    ring_size: f32,    // slider: Ring size, 0.05 to 0.9, step 0.01, default 0.34
    ring_height: f32,  // slider: Ring spikes, 0 to 0.6, step 0.01, default 0.16
    thickness: f32,    // slider: Line thickness, 0.3 to 5, step 0.1, default 1
    color_speed: f32,  // slider: Colour speed, 0 to 1, step 0.01, default 0.05
    color_drift: f32,  // slider: Colour drift, 0 to 5, step 0.1, default 1
};

fn draw(uv: vec2f, p: vec2f) -> vec3f {
    let r = length(p);
    let turn = turn_of(p);
    let k = u.dt * 60.0; // keeps the motion the same at any frame rate

    // Where did this pixel come from? Sampling nearer the centre zooms outward.
    var q = p * (1.0 - k * (params.zoom * (0.006 + 0.008 * u.bass) + params.kick * 0.012 * u.beat));
    let spin = 0.012 * sin(u.time * 0.21) + 0.010 * sin(u.time * 0.13 + r * 3.0);
    q = rotate(q, k * params.swirl * spin * (0.5 + 0.5 * u.mid));
    q += k * params.ripple * 0.0025 * vec2f(
        sin(p.y * 6.0 * params.ripple_scale + u.time * 0.9),
        cos(p.x * 5.0 * params.ripple_scale - u.time * 0.7),
    ) * (0.5 + u.mid);

    // Trails fade while drifting round the colour wheel.
    var color = before(q);
    color = mix(color, color.gbr, min(params.color_drift * 0.012 * k, 1.0));
    color *= fade(params.trails);

    // Waveform ring. Dividing by the slope keeps steep parts equally thick.
    let e = 1.0 / f32(WAVE);
    let amp = params.ring_height;
    let radius = params.ring_size + 0.05 * u.bass + amp * ring_wave(turn);
    let slope = amp * (ring_wave(min(turn + e, 1.0)) - ring_wave(max(turn - e, 0.0)))
        / (2.0 * e * 2.0 * PI * max(r, 0.05));
    let d = abs(r - radius) / sqrt(1.0 + slope * slope);
    let width = params.thickness * (0.006 + 0.004 * u.treble);
    let line = exp(-d * d / (width * width));
    let ink = palette(u.time * params.color_speed + turn + 0.1 * u.treble) * (1.0 + 0.4 * u.beat);
    return mix(color, ink, line);
}

fn look(uv: vec2f, p: vec2f) -> vec3f {
    return before(p);
}
