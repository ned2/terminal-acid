fn part(p: vec2f) -> vec3f {
    let r = length(p);
    let turned = rotate(p, params.twist * exp(-r * r / (params.reach * params.reach)));
    let push = 1.0 + params.ripple * 0.2 * sin(r * 14.0 - me.phase * 5.0);
    return under(turned * push);
}
