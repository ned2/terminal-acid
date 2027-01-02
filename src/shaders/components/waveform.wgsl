fn height_at(x: f32) -> f32 {
    return wave(x / (2.0 * aspect().x) + 0.5) * params.height;
}

fn part(p: vec2f) -> vec3f {
    let q = rotate(p, params.angle * PI) - vec2f(0.0, params.place);
    // Allow for the slope, or steep parts look thin.
    let e = 0.01;
    let slope = (height_at(q.x + e) - height_at(q.x - e)) / (2.0 * e);
    let d = abs(q.y - height_at(q.x)) / sqrt(1.0 + slope * slope);
    let light = stroke(d, params.width) * 1.2 + params.glow * 0.4 * exp(-d * 14.0);
    return under(p) + palette(params.hue + 0.1 * q.x) * light;
}
