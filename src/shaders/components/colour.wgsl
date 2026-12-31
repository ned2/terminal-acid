// Colour shift (operator): moves every colour round the wheel, or pulls them apart.

struct Params {
    shift: f32,  // slider: Shift, 0 to 1, step 0.02, default 0.3
    speed: f32,  // slider: Cycle, 0 to 2, step 0.05, default 0
    vivid: f32,  // slider: Vividness, 0 to 2, step 0.05, default 1
    light: f32,  // slider: Brightness, 0 to 3, step 0.1, default 1
    split: f32,  // slider: Split, 0 to 1, step 0.05, default 0, follows beat +0.6
};

fn part(p: vec2f) -> vec3f {
    let away = 1.0 + params.split * 0.12;
    let c = vec3f(under(p * away).r, under(p).g, under(p / away).b);
    // Turn the colour around the grey axis.
    let angle = (params.shift + me.phase) * 2.0 * PI;
    let axis = vec3f(0.57735);
    let turned = c * cos(angle) + cross(axis, c) * sin(angle) + axis * dot(axis, c) * (1.0 - cos(angle));
    let grey = vec3f(dot(turned, vec3f(0.333)));
    return max(mix(grey, turned, params.vivid), vec3f(0.0)) * params.light;
}
