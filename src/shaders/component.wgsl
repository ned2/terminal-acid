// Shared by the components of the rack, along with common.wgsl. Each file in
// components/ is one component. Its first line gives its name and kind:
//
//   // Cube (source): what it does
//   // Twist (operator): what it does
//
// and it provides:
//
//   struct Params { ... }              its sliders, as described in common.wgsl
//   fn part(p: vec2f) -> vec3f         the picture after this component
//
// A source returns under(p) plus some light of its own. An operator returns
// under() at some other point, or in other colours. Fading in and out is done
// here. before(p) is this component's own last frame, for trails.
//
// A slider can start out connected to the music, by up to the given part of its
// range. The signals are bass, mid, treble, beat and wave:
//   zoom: f32, // slider: Zoom, 0 to 3, step 0.1, default 1, follows bass +0.2
//
// A slider called `speed` is special: `me.phase` moves on by that much each
// second, so it stays smooth while the music moves the slider.

struct Me {
    amount: f32,
    phase: f32,
    unused1: f32,
    unused2: f32,
};

@group(0) @binding(6) var underneath: texture_2d<f32>;
@group(0) @binding(7) var<uniform> me: Me;

// The picture so far, from the components above this one in the list. Sources
// come before all the operators.
fn under(p: vec2f) -> vec3f {
    return textureSampleLevel(underneath, smp, p / aspect() * 0.5 + 0.5, 0.0).rgb;
}

// How lit a line is at distance `d` from its middle; never thinner than a pixel.
fn stroke(d: f32, width: f32) -> f32 {
    let pixel = 2.0 / u.resolution.y;
    let half = max(width * 0.5, pixel * 0.6);
    return 1.0 - smoothstep(half - pixel * 0.5, half + pixel, d);
}

fn draw(uv: vec2f, p: vec2f) -> vec3f {
    return mix(under(p), part(p), me.amount);
}

fn look(uv: vec2f, p: vec2f) -> vec3f {
    return before(p);
}
