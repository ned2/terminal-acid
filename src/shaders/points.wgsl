// Draws the points of a component that has them. common.wgsl tells how to write one.

struct Point {
    at: vec2f,     // its middle, as `p`
    along: vec2f,  // from there to its front
    across: f32,   // how far it goes to each side
    light: vec3f,
    cover: f32,    // how much of what is behind it is hidden, from 0 to 1
};

struct Spot {
    @builtin(position) position: vec4f,
    @location(0) q: vec2f,
    @location(1) @interpolate(flat) light: vec4f,
};

@vertex
fn place(@builtin(vertex_index) corner: u32, @builtin(instance_index) i: u32) -> Spot {
    let it = point(i32(i));
    // Smaller than a pixel it would flicker, so it gets fainter instead.
    let least = 1.6 / u.resolution.y;
    let size = vec2f(length(it.along), it.across);
    let drawn = max(size, vec2f(least));
    let faint = size.x * size.y / (drawn.x * drawn.y) * me.amount;
    let front = select(vec2f(1.0, 0.0), it.along / max(size.x, 1e-6), size.x > 1e-6);

    var spot: Spot;
    spot.q = vec2f(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    let p = it.at + front * spot.q.x * drawn.x + vec2f(-front.y, front.x) * spot.q.y * drawn.y;
    spot.position = vec4f(p / aspect() * vec2f(1.0, -1.0), 0.0, 1.0);
    spot.light = vec4f(clamp(it.light, vec3f(0.0), vec3f(8.0)), clamp(it.cover, 0.0, 1.0)) * faint;
    if faint <= 0.0 {
        spot.position = vec4f(2.0, 2.0, 0.0, 1.0); // out of sight
    }
    return spot;
}

@fragment
fn points(in: Spot) -> @location(0) vec4f {
    return in.light * clamp(shape(in.q), 0.0, 1.0);
}
