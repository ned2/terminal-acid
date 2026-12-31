// Equaliser (source): a bar for each pitch, low on the left.

struct Params {
    bars: f32,   // slider: Bars, 4 to 64, step 1, default 24
    height: f32, // slider: Height, 0 to 2, step 0.05, default 1
    gap: f32,    // slider: Gap, 0 to 0.8, step 0.05, default 0.25
    base: f32,   // slider: Up/down, -1 to 1, step 0.05, default -1
    mirror: f32, // slider: Both ways, 0 to 1, step 0.05, default 0
    hue: f32,    // slider: Colour, 0 to 1, step 0.01, default 0.75
    spread: f32, // slider: Rainbow, 0 to 1, step 0.05, default 0.4
};

fn part(p: vec2f) -> vec3f {
    let x = (p.x / aspect().x * 0.5 + 0.5) * params.bars;
    let across = (floor(x) + 0.5) / params.bars;
    let top = spectrum(across, 0) * params.height * 1.4;
    // Upwards from the base; `mirror` adds bars hanging below it.
    let up = -p.y - params.base;
    let y = select(up, -up / max(params.mirror, 0.001), up < 0.0);
    let pixel = 2.0 / u.resolution.y;
    let side = step(params.gap * 0.5, 0.5 - abs(fract(x) - 0.5) + 0.0001);
    let body = side * step(y, top) * step(0.002, top);
    let tip = side * stroke(abs(y - top), 0.02) * step(0.002, top);
    let light = body * (0.25 + 0.6 * clamp(y / max(top, pixel), 0.0, 1.0)) + tip * 0.8;
    return under(p) + palette(params.hue + across * params.spread) * light;
}
