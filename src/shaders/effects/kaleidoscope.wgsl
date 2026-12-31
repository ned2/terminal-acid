// Kaleidoscope: ribbons and orbs, folded into mirrored segments.

struct Params {
    segments: f32, // slider: Segments, 2 to 24, step 1, default 8
    spin: f32,     // slider: Mirror spin, -2 to 2, step 0.1, default 0.3
    trails: f32,   // slider: Trail length, 0.05 to 4, step 0.05, default 0.5
    pull: f32,     // slider: Zoom, -3 to 3, step 0.1, default 1
    curl: f32,     // slider: Curl, -3 to 3, step 0.1, default 0.8
    ribbon: f32,   // slider: Ribbon wave, 0 to 1, step 0.02, default 0.36
    orbs: f32,     // slider: Orb size, 0 to 0.6, step 0.01, default 0.16
    hue: f32,      // slider: Colour speed, 0 to 1, step 0.01, default 0.2
};

fn draw(uv: vec2f, p: vec2f) -> vec3f {
    let k = u.dt * 60.0;
    let r = length(p);
    var q = p * (1.0 - k * params.pull * (0.004 + 0.006 * u.bass + 0.012 * u.beat));
    q = rotate(q, k * params.curl * 0.012 * cos(r * 4.0 - u.time * 0.4));
    var color = before(q);
    // Old trails drift in colour, so new lines stand out from them.
    color = mix(color, color.gbr, min(0.03 * k, 1.0)) * fade(params.trails);

    // Two crossing ribbons of waveform.
    for (var i = 0; i < 2; i++) {
        let l = rotate(p, u.time * (0.23 + 0.11 * f32(i)) + f32(i) * 1.7);
        let d = abs(l.y - params.ribbon * wave(l.x * 0.4 + 0.5));
        let ink = palette(u.time * params.hue + f32(i) * 0.4 + l.x * 0.35);
        color = mix(color, ink * 1.2, exp(-d * d / 0.00006));
    }

    // Three orbiting rings: bass, mid and treble.
    let levels = vec3f(u.bass, u.mid, u.treble);
    for (var i = 0; i < 3; i++) {
        let n = f32(i);
        let at = vec2f(sin(u.time * (0.5 + 0.13 * n) + n * 2.1), cos(u.time * (0.41 + 0.17 * n) + n)) * 0.6;
        let d = abs(length(p - at) - params.orbs * (0.35 + 0.65 * levels[i]));
        let ink = palette(u.time * params.hue + 0.33 * n + 0.15 + turn_of(p - at));
        color = mix(color, ink * (1.0 + u.beat), exp(-d * d / 0.00012));
    }
    return color;
}

// The folding is only for show: feeding it back would blur into mush.
fn look(uv: vec2f, p: vec2f) -> vec3f {
    let slice = 2.0 * PI / params.segments;
    let angle = turn_of(rotate(p, u.time * params.spin * 0.3)) * 2.0 * PI;
    let folded = abs(angle - slice * floor(angle / slice) - slice * 0.5);
    let drift = u.time * 0.1;
    return before(rotate(vec2f(cos(folded), sin(folded)) * length(p), drift));
}
