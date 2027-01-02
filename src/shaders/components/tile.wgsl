fn tiled(p: vec2f) -> vec3f {
    // In whole tiles, with one in the middle of the screen.
    var q = rotate(p, params.turn * PI) * params.count / (2.0 * aspect()) + 0.5;
    q.y += me.phase;
    let row = floor(q.y);
    q.x += params.stagger * row * 0.5;
    let id = floor(q);
    let odd = abs(id) % 2.0;
    let inside = fract(q) - 0.5;
    let mirrored = inside * (1.0 - 2.0 * odd * params.flip);
    return under(mirrored * 2.0 * aspect());
}

fn part(p: vec2f) -> vec3f {
    // Four looks at each pixel, or shrunken lines break up.
    let o = 0.5 / u.resolution.y;
    return 0.25 * (tiled(p + vec2f(o, o)) + tiled(p + vec2f(-o, o))
        + tiled(p + vec2f(o, -o)) + tiled(p + vec2f(-o, -o)));
}
