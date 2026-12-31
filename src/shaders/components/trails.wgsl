// Zoom trails (operator): old light lingers, flying outwards or inwards.

struct Params {
    linger: f32, // slider: Length, 0.05 to 3, step 0.05, default 0.4
    zoom: f32,   // slider: Fly out/in, -2 to 2, step 0.05, default 0.2, follows bass +0.3
    turn: f32,   // slider: Swirl, -2 to 2, step 0.05, default 0.2
};

fn part(p: vec2f) -> vec3f {
    let origin = rotate(p, -params.turn * u.dt) * exp(-params.zoom * u.dt);
    return max(under(p), before(origin) * fade(params.linger));
}
