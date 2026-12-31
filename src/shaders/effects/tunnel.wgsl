// Tunnel: flying down a pipe whose tiles light up with the spectrum.

struct Params {
    speed: f32,  // slider: Speed, 0 to 5, step 0.1, default 1
    sides: f32,  // slider: Tiles around, 3 to 32, step 1, default 14
    length: f32, // slider: Tile length, 0.2 to 3, step 0.1, default 1
    twist: f32,  // slider: Twist, -3 to 3, step 0.1, default 0.8
    wander: f32, // slider: Wander, 0 to 1, step 0.05, default 0.4
    glow: f32,   // slider: Tile glow, 0 to 4, step 0.1, default 1.6
    edges: f32,  // slider: Edge light, 0 to 3, step 0.1, default 0.8
    blur: f32,   // slider: Motion blur, 0 to 0.95, step 0.05, default 0.5
    hue: f32,    // slider: Colour spread, 0 to 1, step 0.01, default 0.22
};

fn draw(uv: vec2f, p: vec2f) -> vec3f {
    let centre = params.wander * vec2f(sin(u.time * 0.37), 0.7 * cos(u.time * 0.29));
    let q = p - centre;
    let r = max(length(q), 0.001);
    let depth = 0.6 / r;
    let z = depth + u.travel * 1.5 + 0.25 * u.beat;

    // The pipe wall unrolled into a grid of tiles.
    let turn = fract(turn_of(q) + params.twist * (0.06 * depth + 0.1 * sin(u.time * 0.17)));
    let grid = vec2f(turn * params.sides, z / params.length);
    let tile = floor(grid);
    let inside = abs(fract(grid) - 0.5) * 2.0; // 0 mid-tile, 1 at its edge

    // Each tile listens to one pitch, mirrored so the two ends of it meet.
    let pitch = abs(((tile.x + 0.5) / params.sides) * 2.0 - 1.0);
    let level = spectrum(pitch, 0);
    let flicker = 0.35 + 0.65 * hash(vec2f(tile.x, tile.y % 512.0));
    let ink = palette(tile.y * params.hue * 0.5 + pitch * params.hue * 2.0 + u.time * 0.03);
    let body = 1.0 - smoothstep(0.55, 0.95, max(inside.x, inside.y));
    let edge = smoothstep(0.86, 0.98, max(inside.x, inside.y));

    var color = ink * body * params.glow * flicker * (0.16 + 0.12 * u.mid + 1.8 * level * level);
    color += ink.brg * edge * params.edges * (0.25 + 0.4 * u.bass);
    // Darkness ahead hides tiles too small to draw, with a light at the end.
    color *= exp(-0.16 * depth) * 1.3;
    color += palette(u.time * 0.05 + 0.5) * exp(-r * 14.0) * (0.3 + 0.7 * u.bass);

    let trail = before(centre + q * 0.985);
    return mix(color, trail, pow(params.blur, u.dt * 60.0));
}

fn look(uv: vec2f, p: vec2f) -> vec3f {
    return before(p);
}
