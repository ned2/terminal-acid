// Polar (operator): wraps the picture round a circle, with its bottom edge at
// the middle. Bars become a sunburst, and hills a planet.

struct Params {
    repeats: f32, // slider: Repeats, 1 to 8, step 1, default 2
    inner: f32,   // slider: Hole, 0 to 1, step 0.05, default 0.3
    size: f32,    // slider: Size, 0.2 to 3, step 0.05, default 0.9, follows bass +0.2
    speed: f32,   // slider: Turn, -2 to 2, step 0.05, default 0.1
    swirl: f32,   // slider: Swirl, -2 to 2, step 0.05, default 0
};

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
