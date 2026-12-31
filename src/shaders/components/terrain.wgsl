// Terrain (source): hills made of the last few seconds of sound, rolling away.

struct Params {
    height: f32,  // slider: Height, 0 to 3, step 0.1, default 1
    horizon: f32, // slider: Horizon, -0.8 to 0.8, step 0.05, default 0.15
    depth: f32,   // slider: Spacing, 0.03 to 0.5, step 0.01, default 0.14
    width: f32,   // slider: Thickness, 0.002 to 0.05, step 0.002, default 0.008
    solid: f32,   // slider: Solid, 0 to 1, step 0.05, default 1
    hue: f32,     // slider: Colour, 0 to 1, step 0.01, default 0.8
    spread: f32,  // slider: Rainbow, 0 to 1, step 0.05, default 0.35
};

const LINES: i32 = 40;

// How high the ground is: bass in the middle, treble at the sides.
fn ground(x: f32, row: i32) -> f32 {
    let bumps = 0.06 * sin(x * 5.0 + f32(row)) + 0.06;
    return (spectrum(abs(x) * 0.42, row) + bumps) * params.height * 0.6;
}

fn part(p: vec2f) -> vec3f {
    // From the nearest line to the furthest, stopping at the first one that
    // hides this point.
    for (var i = 0; i < LINES; i++) {
        let far = f32(i) + u.scroll;
        let z = 1.0 + far * params.depth;
        let x = p.x * z;
        let line = -params.horizon + (1.15 + params.horizon - ground(x, i)) / z;
        let d = p.y - line;
        var lit = 0.0;
        if abs(d) < params.width * 2.0 + 8.0 / u.resolution.y {
            // Allow for the slope, or steep parts look thin.
            let slope = (ground(x + 0.02, i) - ground(x - 0.02, i)) / 0.04;
            lit = stroke(abs(d) / min(sqrt(1.0 + slope * slope), 4.0), params.width);
        }
        if lit > 0.0 || d > 0.0 {
            let dim = 1.0 - far / f32(LINES + 1);
            let color = palette(params.hue + far / f32(LINES) * params.spread);
            let hill = under(p) * (1.0 - params.solid) + color * 0.05 * dim;
            let behind = select(under(p), hill, d > 0.0);
            return mix(behind, color * (0.4 + 1.0 * dim), lit * dim);
        }
    }
    return under(p);
}
