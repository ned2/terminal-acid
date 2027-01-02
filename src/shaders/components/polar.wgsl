fn part(p: vec2f) -> vec3f {
    let r = length(p);
    let out = (r - params.inner) / params.size;
    let turn = turn_of(p) + me.phase * 0.2 + params.swirl * out * 0.3;
    // There and back again each time, so that the ends meet.
    let across = abs(fract(turn * params.repeats) * 2.0 - 1.0);
    let wrapped = under(vec2f((across * 2.0 - 1.0) * aspect().x, 1.0 - 2.0 * out));
    // The middle would be a blur of one point.
    return wrapped * smoothstep(0.0, 0.05, r - params.inner * 0.85);
}
