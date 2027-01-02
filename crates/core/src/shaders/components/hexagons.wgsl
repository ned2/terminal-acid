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
