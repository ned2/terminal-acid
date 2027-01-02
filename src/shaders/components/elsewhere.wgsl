// Elsewhere (operator): folds the picture into a living mandala in curved space,
// where every cell holds all of it again, and a drop breaks through into a tunnel.

struct Params {
    petals: f32,  // slider: Petals, 4 to 12, step 2, default 6
    crowd: f32,   // slider: Crowding, 4 to 8, step 1, default 4
    depth: f32,   // slider: Depth, 0.5 to 4, step 0.1, default 1.8, follows bass +0.1
    speed: f32,   // slider: Fly, -2 to 2, step 0.05, default 0.3
    tunnel: f32,  // slider: Break through, 0 to 1, step 0.05, default 0, follows drop +1
    nest: f32,    // slider: Worlds within, 0 to 0.9, step 0.05, default 0.6
    view: f32,    // slider: Cell view, 0.2 to 2, step 0.05, default 0.8
    breathe: f32, // slider: Breathing, 0 to 1, step 0.05, default 0.4
    jewels: f32,  // slider: Jewels, 0 to 1, step 0.05, default 0.5, follows treble +0.3
    colour: f32,  // slider: Iridescence, 0 to 1, step 0.05, default 0.5
};
// This is a tiling of the hyperbolic plane, which has more room in it than flat
// space could hold, worked out in the unit disc (the Poincaré model). Its cells have `petals` sides, and `crowd` of them meet at
// each corner. Mirrors cut each cell into slices, and folding along them brings
// any point into the one slice that shows the picture.

struct Cell {
    slice: f32,  // the angle of one slice
    step: f32,   // going this far along the x axis brings the same view again
    mirror: f32, // the side of the cell is part of a circle around this x,
    bend: f32,   // with this radius
    corner: f32, // how far out the corners are
};

fn cell() -> Cell {
    // With an even number, opposite sides are parallel, so that flying can loop.
    let sides = clamp(2.0 * round(params.petals * 0.5), 4.0, 12.0);
    // Four squares at each corner would be flat.
    let crowd = max(round(params.crowd), select(4.0, 5.0, sides < 5.0));
    let slice = PI / sides;
    let side = acosh(cos(PI / crowd) / sin(slice));
    let mirror = 1.0 / tanh(side);
    let corner = 1.0 / (tan(slice) * tan(PI / crowd));
    return Cell(slice, 2.0 * side, mirror, sqrt(mirror * mirror - 1.0), sqrt((corner - 1.0) / (corner + 1.0)));
}

// Moves the whole plane along the x axis.
fn fly(z: vec2f, far: f32) -> vec2f {
    let h = tanh(far * 0.5);
    let below = vec2f(1.0 + h * z.x, h * z.y);
    let above = vec2f(z.x + h, z.y);
    return vec2f(dot(above, below), above.y * below.x - above.x * below.y) / dot(below, below);
}

// Turns the colour around the grey axis, but never makes it brighter: what is
// nested goes through this again on every frame.
fn turn_colour(c: vec3f, turn: f32) -> vec3f {
    let axis = vec3f(0.57735);
    let angle = turn * 2.0 * PI;
    let grey = dot(c, vec3f(0.3333));
    let turned = c * cos(angle) + cross(axis, c) * sin(angle) + vec3f(grey * (1.0 - cos(angle)));
    let vivid = max(mix(vec3f(grey), turned, 1.0 + 0.5 * params.colour), vec3f(0.0));
    let most = max(c.r, max(c.g, c.b));
    return vivid * min(1.0, most / max(max(vivid.r, max(vivid.g, vivid.b)), 0.0001));
}

// The picture at a point of the disc. `far` is how far away it seems.
fn folded(start: vec2f, far: f32, c: Cell) -> vec3f {
    var z = start;
    var odd = false; // mirrored an odd number of times
    for (var i = 0; i < 16; i++) {
        let angle = atan2(z.y, z.x);
        let fold = angle - 2.0 * c.slice * round(angle / (2.0 * c.slice));
        odd = odd != (fold < 0.0);
        z = length(z) * vec2f(cos(fold), abs(sin(fold)));
        let out = z - vec2f(c.mirror, 0.0);
        let near = dot(out, out);
        if near >= c.bend * c.bend {
            break;
        }
        z = vec2f(c.mirror, 0.0) + out * c.bend * c.bend / near;
        odd = !odd;
    }
    let at = z / c.corner;
    let fresh = under(rotate(at * params.view, me.phase * 0.4));
    let nested = before(at * 0.95) * params.nest;
    // The cuts below take away about as much light as this adds.
    var light = max(fresh * (1.0 + params.jewels), nested);

    // Each slice is cut like a gem, with a facet along each of its mirrors.
    let edges = vec3f(
        z.y,
        dot(z, vec2f(sin(c.slice), -cos(c.slice))),
        length(z - vec2f(c.mirror, 0.0)) - c.bend) / c.corner;
    let nearest = min(edges.x, min(edges.y, edges.z));
    let facet = select(select(2.0, 1.0, edges.y == nearest), 0.0, edges.x == nearest);
    let shine = 0.5 + 0.5 * cos(facet * 2.1 + select(0.0, PI, odd) + me.phase * 1.5 + far);
    let groove = smoothstep(0.0, 0.035, nearest);
    light *= mix(1.0, (0.35 + 0.65 * shine) * groove, params.jewels);
    light += fresh * params.jewels * pow(shine, 6.0) * groove * 0.8;

    let bright = dot(light, vec3f(0.3333));
    let turn = far * 0.14 - me.phase * 0.12 + 0.3 * min(bright, 1.0)
        + 0.4 * length(at) + select(0.0, 0.2, odd);
    return turn_colour(light, params.colour * turn);
}

fn flower(p: vec2f, c: Cell, flown: f32) -> vec3f {
    let petals = PI / c.slice;
    let swell = sin(length(p) * 5.0 - u.time * 1.1 + 0.8 * sin(atan2(p.y, p.x) * petals));
    let far = length(p) * params.depth * (1.0 + params.breathe * 0.12 * swell);
    // Distances from the middle are true, so curved space fills the screen.
    let z = normalize(p + vec2f(0.00001, 0.0)) * tanh(far * 0.5);
    // Cells get smaller with distance. Those near the size of a pixel would only
    // flicker, so they go dark.
    let pixel = 2.0 / u.resolution.y * sinh(far) / max(length(p), 0.001);
    let clear = 1.0 - 0.8 * smoothstep(0.03, 0.15, pixel / c.step);
    return folded(fly(rotate(z, me.phase * 0.25), flown), far, c) * clear;
}

fn tunnel(p: vec2f, c: Cell, flown: f32) -> vec3f {
    const WALLS: f32 = 3.0;
    const WIDE: f32 = 1.15; // below PI / 2, where a wall would hold endless cells
    let r = max(length(p), 0.01);
    let along = log(r) * WALLS * 2.0 * WIDE / PI;
    let turn = turn_of(p) + me.phase * 0.03 + 0.06 * log(r)
        + params.breathe * 0.02 * sin(log(r) * 3.0 + u.time * 1.1);
    // Back and forth, so that the walls mirror each other.
    let up = (abs(fract(turn * WALLS) * 2.0 - 1.0) * 2.0 - 1.0) * WIDE;
    // tanh of a complex number turns a straight band into the disc.
    let x = along - flown;
    let back = x - c.step * round(x / c.step);
    let z = vec2f(sinh(back), sin(up)) / (cosh(back) + cos(up));
    return folded(z, -along, c) * smoothstep(0.02, 0.3, r);
}

fn seen(p: vec2f, c: Cell, flown: f32) -> vec3f {
    // The tunnel opens in the middle, until it is all there is.
    let hole = params.tunnel * (length(aspect()) + 0.3);
    let inside = (1.0 - smoothstep(hole - 0.3, hole, length(p))) * step(0.001, params.tunnel);
    var light = vec3f(0.0);
    if inside < 1.0 {
        light += flower(p, c, flown) * (1.0 - inside);
    }
    if inside > 0.0 {
        light += tunnel(p, c, flown) * inside;
    }
    return light;
}

fn part(p: vec2f) -> vec3f {
    let c = cell();
    let flown = fract(me.phase * 0.5) * c.step;
    // Two looks at each pixel, as the far cells are tiny.
    let o = vec2f(0.5, 0.25) / u.resolution.y;
    return 0.5 * (seen(p + o, c, flown) + seen(p - o, c, flown));
}
