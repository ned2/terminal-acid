// Coral: a living pattern that grows, splits and flows. Sharpening the last
// frame over and over makes it organise itself into spots and stripes.
// Red holds the pattern, green follows it slowly, and blue marks sound.

struct Params {
    size: f32,   // slider: Pattern size, 0.4 to 3, step 0.1, default 1
    growth: f32, // slider: Growth, 0.02 to 0.6, step 0.02, default 0.2
    spots: f32,  // slider: Spots or gaps, -1 to 1, step 0.05, default 0
    flow: f32,   // slider: Flow, 0 to 4, step 0.1, default 1
    swell: f32,  // slider: Bass swell, 0 to 3, step 0.1, default 1
    relief: f32, // slider: Relief, 0 to 3, step 0.1, default 1
    hue: f32,    // slider: Colour speed, 0 to 1, step 0.01, default 0.05
};

// Average of the pattern over a ring of points.
fn around(p: vec2f, radius: f32, count: i32) -> f32 {
    var sum = 0.0;
    for (var i = 0; i < count; i++) {
        let a = 2.0 * PI * (f32(i) + 0.5) / f32(count);
        sum += min(before(p + radius * vec2f(cos(a), sin(a))).r, 1.0);
    }
    return sum / f32(count);
}

fn draw(uv: vec2f, p: vec2f) -> vec3f {
    let k = u.dt * 60.0;
    let r = length(p);
    var q = p * (1.0 - k * params.flow * (0.0015 + 0.004 * u.beat));
    q = rotate(q, k * params.flow * 0.003 * sin(u.time * 0.2 + r * 4.0));
    let last = min(before(q), vec3f(1.0));

    let size = 0.016 * params.size * (1.0 + 0.12 * params.swell * (u.bass - 1.0));
    let near = (last.r + 2.0 * around(q, size, 8)) / 3.0;
    let far = (around(q, size * 2.0, 12) + around(q, size * 3.0, 16)) * 0.5;
    let grain = (hash(uv * u.resolution + fract(u.time) * 97.0) - 0.5) * 0.02;
    let wanted = smoothstep(-0.05, 0.05, near - far + params.spots * 0.04 + grain);
    var grown = mix(last.r, wanted, min(params.growth * k, 1.0));

    // The waveform burns a ring through it, which then heals.
    let d = abs(r - 0.55 - 0.3 * ring_wave(turn_of(p)));
    let burn = exp(-d * d / 0.0002) * min(u.mid, 1.5) / 1.5;
    grown = mix(grown, 1.0 - wanted, burn * 0.6);

    let slow = mix(last.g, grown, min(0.03 * k, 1.0));
    return vec3f(grown, slow, max(last.b * fade(0.35), burn));
}

fn look(uv: vec2f, p: vec2f) -> vec3f {
    let c = before(p);
    let e = 3.0 / u.resolution.y;
    let slope = vec2f(before(p + vec2f(e, 0.0)).r - before(p - vec2f(e, 0.0)).r,
        before(p + vec2f(0.0, e)).r - before(p - vec2f(0.0, e)).r);
    let light = params.relief * dot(slope, vec2f(-0.5, -0.8));
    let tone = u.time * params.hue + length(p) * 0.25 + c.g * 0.35;
    let ground = palette(tone + 0.45) * 0.10;
    let flesh = palette(tone) * (0.55 + 0.25 * u.bass);
    return mix(ground, flesh, c.r) + light * 0.6 + c.b * palette(tone + 0.3) * 0.9;
}
