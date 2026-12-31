// Orb (source): a solid ball whose surface spikes with the sound.

struct Params {
    size: f32,   // slider: Size, 0.1 to 1.2, step 0.05, default 0.5
    spikes: f32, // slider: Spikes, 0 to 2, step 0.05, default 0.6
    detail: f32, // slider: Detail, 2 to 16, step 1, default 7
    speed: f32,  // slider: Spin, -4 to 4, step 0.1, default 0.4
    x: f32,      // slider: Left/right, -1.5 to 1.5, step 0.05, default 0
    y: f32,      // slider: Up/down, -1 to 1, step 0.05, default 0
    rim: f32,    // slider: Rim light, 0 to 3, step 0.1, default 1.2
    hue: f32,    // slider: Colour, 0 to 1, step 0.01, default 0.95
};

// Roughly how far a point is from the surface, for a ball of radius 1.
fn surface(at: vec3f) -> f32 {
    let r = length(at);
    let n = at / max(r, 0.001);
    let turned = vec3f(rotate(n.xz, me.phase), n.y);
    let s = sin(turned * params.detail);
    // Bass pushes out the middle, and treble the top and bottom.
    let away = abs(n.y);
    let level = 0.1 + 0.3 * mix(mix(u.bass, u.mid, smoothstep(0.0, 0.5, away)), u.treble, smoothstep(0.4, 1.0, away));
    return r - 1.0 - params.spikes * 0.45 * level * (s.x * s.y * s.z);
}

fn part(p: vec2f) -> vec3f {
    let q = (p - vec2f(params.x, -params.y)) / params.size;
    let reach = 1.0 + params.spikes * 0.51;
    if length(q) > reach + 0.6 {
        return under(p);
    }
    var at = vec3f(q, -reach);
    var closest = 10.0;
    var hit = false;
    for (var i = 0; i < 40; i++) {
        let d = surface(at);
        closest = min(closest, d);
        if d < 0.004 {
            hit = true;
            break;
        }
        at.z += d * 0.55;
        if at.z > 0.6 {
            break;
        }
    }
    let color = palette(params.hue + 0.12 * q.y);
    if !hit {
        let halo = exp(-max(closest, 0.0) * 9.0) * (1.0 - smoothstep(reach + 0.2, reach + 0.6, length(q)));
        return under(p) + color * halo * 0.35 * params.rim;
    }
    let e = vec2f(0.01, 0.0);
    let here = surface(at);
    let normal = normalize(vec3f(
        surface(at + e.xyy) - here, surface(at + e.yxy) - here, surface(at + e.yyx) - here));
    let sun = max(dot(normal, normalize(vec3f(-0.5, -0.7, -0.6))), 0.0);
    let rim = pow(1.0 - max(-normal.z, 0.0), 2.5) * params.rim;
    let peak = smoothstep(1.0, 1.3, length(at));
    return color * (0.06 + 0.6 * sun) + palette(params.hue + 0.35) * rim * 0.8
        + vec3f(pow(sun, 24.0) * 0.6) + color * peak * 0.8;
}
