// Edges (operator): keeps only the outlines, like neon.

struct Params {
    width: f32,    // slider: Thickness, 0.5 to 8, step 0.5, default 1.5
    strength: f32, // slider: Strength, 0.2 to 6, step 0.2, default 1.4, follows beat +0.3
    keep: f32,     // slider: Keep picture, 0 to 1, step 0.05, default 0
    tint: f32,     // slider: Tint, 0 to 1, step 0.05, default 0
    hue: f32,      // slider: Tint colour, 0 to 1, step 0.01, default 0.5
};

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
