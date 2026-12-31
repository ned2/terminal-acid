// Tile (operator): repeats the picture in a grid.

struct Params {
    count: f32,   // slider: Count, 1 to 9, step 1, default 3
    flip: f32,    // slider: Mirrored, 0 to 1, step 1, default 1
    stagger: f32, // slider: Stagger, 0 to 1, step 0.05, default 0
    speed: f32,   // slider: Scroll, -2 to 2, step 0.05, default 0, follows bass +0.2
    turn: f32,    // slider: Angle, 0 to 1, step 0.02, default 0
};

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
