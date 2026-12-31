// Hexagons (source): a mesh whose cells light up by pitch, low in the middle.

struct Params {
    size: f32,  // slider: Cell size, 0.05 to 1, step 0.01, default 0.25
    width: f32, // slider: Line width, 0 to 0.3, step 0.01, default 0.04
    fill: f32,  // slider: Cell glow, 0 to 2, step 0.1, default 0.8
    speed: f32, // slider: Turn, -2 to 2, step 0.05, default 0.1
    bulge: f32, // slider: Bulge, -1 to 1, step 0.05, default 0
    hue: f32,   // slider: Colour, 0 to 1, step 0.01, default 0.55
};

const ROW: vec2f = vec2f(1.0, 1.7320508);

fn part(p: vec2f) -> vec3f {
    let bent = p * max(1.0 - params.bulge * 0.6 * exp(-dot(p, p) * 1.5), 0.1);
    let q = rotate(bent, me.phase) / params.size;
    // Hexagon centres form two interleaved grids; take the nearer one.
    let a = floor(q / ROW + 0.5) * ROW;
    let b = (floor(q / ROW) + 0.5) * ROW;
    let middle = select(b, a, length(q - a) < length(q - b));
    let o = abs(q - middle);
    let edge = 0.5 - max(o.x, dot(o, normalize(ROW)));

    let far = length(middle) * params.size;
    let level = spectrum(far * 0.55, 0);
    let twinkle = 0.6 + 0.4 * hash(middle + 40.0);
    let line = stroke(edge * params.size, params.width * params.size) * step(0.001, params.width);
    let light = line * (0.25 + 0.9 * level) + params.fill * level * level * twinkle * (0.4 + edge);
    return under(p) + palette(params.hue + far * 0.12) * light;
}
