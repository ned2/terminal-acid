const SHEETS: i32 = 10;

fn part(p: vec2f) -> vec3f {
    let outward = p / max(length(p), 0.001);
    var light = vec3f(0.0);
    // Each sheet of stars comes from far away, passes, and starts again.
    for (var i = 0; i < SHEETS; i++) {
        let trip = f32(i) / f32(SHEETS) + me.phase * 0.2;
        let near = fract(trip);
        let scale = 7.0 * (1.0 - near) + 0.15;
        let q = p * scale + f32(i) * 17.3 + 100.0;
        let id = floor(q) + 61.0 * (floor(trip) % 64.0);
        if hash(id + 5.0) > params.density {
            continue;
        }
        let star = 0.5 + 0.5 * (vec2f(hash(id), hash(id + 31.0)) - 0.5);
        let d = (fract(q) - star) / scale;
        // Stretched along the way it is flying.
        let along = dot(d, outward) / (1.0 + params.streak * near);
        let across = dot(d, vec2f(-outward.y, outward.x));
        let radius = params.size * (0.3 + near);
        let shine = stroke(length(vec2f(along, across)), radius * 2.0);
        let seen = smoothstep(0.0, 0.4, near) * (1.0 - smoothstep(0.9, 1.0, near));
        let tint = mix(vec3f(1.0), palette(params.hue + 0.3 * hash(id + 9.0)), params.vivid);
        light += tint * shine * seen * 1.4;
    }
    return under(p) + light;
}
