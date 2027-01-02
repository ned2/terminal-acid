// Puts a picture into the history of a component, smaller, and with its light made to
// fit from 0 to 1. Not a component itself.

struct Params {
    wide: f32,  // of what it is put into, in pixels
    high: f32,
};

fn part(p: vec2f) -> vec3f {
    // Four looks around the middle of each pixel, so that no thin line is missed.
    let a = aspect() / vec2f(params.wide, params.high) * 0.5;
    let b = vec2f(a.x, -a.y);
    let c = 0.25 * (under(p + a) + under(p - a) + under(p + b) + under(p - b));
    return c / (1.0 + max(c.r, max(c.g, c.b)));
}
