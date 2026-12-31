// Kaleidoscope (operator): mirrors one slice of the picture all the way round.

struct Params {
    slices: f32, // slider: Slices, 2 to 16, step 1, default 6
    speed: f32,  // slider: Turn, -2 to 2, step 0.05, default 0.15
    zoom: f32,   // slider: Zoom, 0.3 to 3, step 0.05, default 0.9, follows bass +0.2
    shift: f32,  // slider: Off centre, 0 to 1, step 0.05, default 0.2
};

fn part(p: vec2f) -> vec3f {
    let slice = PI / params.slices;
    let turned = atan2(p.y, p.x) / slice;
    // Back and forth across the slice, so neighbours mirror each other.
    let fold = abs(turned - 2.0 * floor(turned * 0.5 + 0.5)) * slice;
    let q = vec2f(cos(fold), sin(fold)) * length(p) / params.zoom;
    return under(rotate(q + vec2f(params.shift, 0.0), me.phase));
}
