fn part(p: vec2f) -> vec3f {
    // Thickness is in pixels of a 720-line picture, but at least one real one.
    let e = max(params.width * 2.0 / 720.0, 1.0 / u.resolution.y);
    let a = under(p + vec2f(-e, -e));
    let b = under(p + vec2f(e, -e));
    let c = under(p + vec2f(-e, e));
    let d = under(p + vec2f(e, e));
    // The change along each diagonal.
    let lines = sqrt((a - d) * (a - d) + (b - c) * (b - c)) * params.strength;
    let neon = palette(params.hue) * dot(lines, vec3f(0.5));
    return mix(lines, neon, params.tint) + under(p) * params.keep;
}
