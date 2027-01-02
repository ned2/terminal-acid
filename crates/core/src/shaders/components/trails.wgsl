fn part(p: vec2f) -> vec3f {
    let origin = rotate(p, -params.turn * u.dt) * exp(-params.zoom * u.dt);
    return max(under(p), before(origin) * fade(params.linger));
}
