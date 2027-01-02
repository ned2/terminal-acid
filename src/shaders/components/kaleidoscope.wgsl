fn part(p: vec2f) -> vec3f {
    let slice = PI / params.slices;
    let turned = atan2(p.y, p.x) / slice;
    // Back and forth across the slice, so neighbours mirror each other.
    let fold = abs(turned - 2.0 * floor(turned * 0.5 + 0.5)) * slice;
    let q = vec2f(cos(fold), sin(fold)) * length(p) / params.zoom;
    return under(rotate(q + vec2f(params.shift, 0.0), me.phase));
}
