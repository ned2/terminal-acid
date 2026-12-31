// Twist (operator): winds the picture up around the middle, and ripples it.

struct Params {
    twist: f32,  // slider: Twist, -4 to 4, step 0.1, default 0.6, follows bass +0.2
    reach: f32,  // slider: Reach, 0.1 to 2, step 0.05, default 0.8
    ripple: f32, // slider: Ripple, 0 to 1, step 0.05, default 0
    speed: f32,  // slider: Ripple speed, -4 to 4, step 0.1, default 1
};

fn part(p: vec2f) -> vec3f {
    let r = length(p);
    let turned = rotate(p, params.twist * exp(-r * r / (params.reach * params.reach)));
    let push = 1.0 + params.ripple * 0.2 * sin(r * 14.0 - me.phase * 5.0);
    return under(turned * push);
}
