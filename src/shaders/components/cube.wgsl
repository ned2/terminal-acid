// Cube (source): a spinning wireframe cube.

struct Params {
    size: f32,  // slider: Size, 0.1 to 2, step 0.05, default 0.7, follows beat +0.2
    speed: f32, // slider: Spin, -4 to 4, step 0.1, default 0.6
    width: f32, // slider: Thickness, 0.005 to 0.1, step 0.005, default 0.02
    x: f32,     // slider: Left/right, -1.5 to 1.5, step 0.05, default 0
    y: f32,     // slider: Up/down, -1 to 1, step 0.05, default 0
    glow: f32,  // slider: Glow, 0 to 2, step 0.1, default 0.6
    hue: f32,   // slider: Colour, 0 to 1, step 0.01, default 0.05
};

// A corner on screen, and how near it is.
fn corner(i: u32) -> vec3f {
    var c = vec3f(f32(i & 1u), f32((i >> 1u) & 1u), f32((i >> 2u) & 1u)) * 2.0 - 1.0;
    let turned = rotate(c.xz, me.phase);
    c = vec3f(turned.x, c.y, turned.y);
    let tipped = rotate(c.yz, me.phase * 0.7 + 0.5);
    c = vec3f(c.x, tipped) * 0.577;
    return vec3f(c.xy * 2.6 / (2.6 + c.z) * params.size, c.z);
}

fn part(p: vec2f) -> vec3f {
    let q = p - vec2f(params.x, -params.y);
    // Nothing reaches this far out, so skip the work.
    if length(q) > params.size * 1.7 + 0.4 {
        return under(p);
    }
    var corners: array<vec3f, 8>;
    for (var i = 0u; i < 8u; i++) {
        corners[i] = corner(i);
    }
    var light = 0.0;
    for (var i = 0u; i < 8u; i++) {
        for (var axis = 0u; axis < 3u; axis++) {
            let j = i | (1u << axis);
            if j == i {
                continue;
            }
            let a = corners[i];
            let along = corners[j] - a;
            let t = clamp(dot(q - a.xy, along.xy) / max(dot(along.xy, along.xy), 0.00001), 0.0, 1.0);
            let d = length(q - a.xy - along.xy * t);
            let near = 0.7 - 0.5 * (a.z + along.z * t); // far edges are dimmer
            light = max(light, near * (stroke(d, params.width) * 1.3 + params.glow * 0.4 * exp(-d * 18.0)));
        }
    }
    let edge = smoothstep(params.size * 1.7 + 0.4, params.size * 1.7, length(q));
    return under(p) + palette(params.hue + 0.15 * q.y) * light * edge;
}
