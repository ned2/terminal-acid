// City (source): flies down the streets of a neon city. What the sources before it
// draw is the sky, far behind the towers.

struct Params {
    speed: f32,    // slider: Fly, -4 to 4, step 0.1, default 0.5, follows bass +0.1
    height: f32,   // slider: Towers, 0 to 3, step 0.1, default 1
    altitude: f32, // slider: Altitude, 0.2 to 5, step 0.1, default 0.9
    weave: f32,    // slider: Weaving, 0 to 1, step 0.05, default 0.5
    bank: f32,     // slider: Banking, 0 to 1, step 0.05, default 0.4
    rise: f32,     // slider: Pitch height, 0 to 2, step 0.1, default 0.3
    windows: f32,  // slider: Windows, 0 to 1, step 0.05, default 0.5
    neon: f32,     // slider: Neon, 0 to 3, step 0.1, default 1
    pulse: f32,    // slider: Beat light, 0 to 3, step 0.1, default 1.2
    fog: f32,      // slider: Fog, 0.02 to 0.3, step 0.02, default 0.06
    haze: f32,     // slider: Haze, 0 to 2, step 0.1, default 0.4, follows bass +0.2
    spire: f32,    // slider: Spire, 0 to 1, step 0.05, default 0
    lift: f32,     // slider: Sky height, -0.5 to 1, step 0.05, default 0.3
    hue: f32,      // slider: Colour, 0 to 1, step 0.01, default 0.5
};
// Blocks are squares of 1 by 1, and the street is the two rows in the middle.

const GAP: f32 = 0.1; // between a tower and the edge of its block
const STOREYS: f32 = 7.0; // in a height of 1

// The block's number, which comes round again with the loop.
fn block(cell: vec2f) -> vec2f {
    return vec2f(cell.x + 200.0, cell.y - LOOP * floor(cell.y / LOOP));
}

fn loudness(id: vec2f) -> f32 {
    return spectrum(0.05 + 0.75 * hash(id + 31.0), 0);
}

// How tall the tower is, or 0 if there is none.
fn tower(cell: vec2f) -> f32 {
    let away = abs(cell.x + 0.5) - 0.5; // 0 on the street
    if away < 0.5 {
        return 0.0;
    }
    let id = block(cell);
    let own = hash(id);
    // Lower beside the street, so that there is a skyline behind.
    let tall = (0.5 + 3.3 * own * own) * (0.55 + 0.45 * smoothstep(1.0, 4.0, away));
    return (tall + params.rise * loudness(id)) * params.height;
}

// A line along an edge: a bright core, and a glow around it.
fn tube(d: f32, pixel: f32) -> f32 {
    let core = smoothstep(0.016 + pixel, 0.008, d) * min(0.02 / max(pixel, 0.001), 1.0);
    return core + 0.22 * exp(-d * 22.0);
}

// The glow over the horizon, where `b` has the vanishing point at 0.
fn haze(b: vec2f) -> vec3f {
    let glow = exp(-length(b * vec2f(0.8, 2.2)) * 3.2) + 0.25 * exp(-abs(b.y) * 7.0);
    return palette(params.hue - 0.33) * glow * params.haze * 0.8;
}

// What is behind it all.
fn sky(b: vec2f) -> vec3f {
    var light = under(b + vec2f(0.0, params.lift));
    let up = -b.y;
    if params.spire > 0.0 {
        // A tower too far away to ever get closer. Each storey is one pitch.
        let top = params.spire * 0.95;
        let y = up / top;
        let wide = 0.2 * params.spire * (1.0 - 0.75 * smoothstep(0.0, 1.0, floor(y * 5.0) / 5.0)) * step(y, 1.0);
        let mast = 0.004 * step(1.0, y) * step(y, 1.25);
        if up > 0.0 && abs(b.x) < wide + mast {
            let storeys = 30.0 * params.spire;
            let storey = floor(y * storeys);
            let level = spectrum(storey / storeys * 0.85, 0);
            let lit = smoothstep(0.02, -0.02, abs(b.x) / max(wide, 0.001) - 0.25 - level);
            let line = smoothstep(0.5, 0.3, abs(fract(y * storeys) - 0.5));
            let color = palette(params.hue - 0.4 + 0.35 * y);
            light = color * (0.08 + lit * line * 1.1) + color * step(1.0, y);
        }
        light += palette(params.hue - 0.33) * 0.12 * params.spire
            * exp(-max(abs(b.x) - wide, 0.0) * 12.0) * smoothstep(1.3, 0.3, y) * step(0.0, up);
    }
    return light + haze(b);
}

fn part(p: vec2f) -> vec3f {
    let c = flying(journey(me.phase * 3.0), vec2f(0.42, 0.12) * params.weave, params.bank * 2.0);
    let eye = vec3f(c.eye.x, params.altitude - c.eye.y, c.eye.z); // y is now up
    let down = ray_through(p, c);
    let ray = vec3f(down.x, -down.y, max(down.z, 0.02));
    let b = down.xy / max(down.z, 0.02) * FOCAL;

    // From block to block, until something is in the way.
    let flat_ray = select(ray.xz, vec2f(0.00001), abs(ray.xz) < vec2f(0.00001));
    let forward = step(vec2f(0.0), flat_ray);
    let way = forward * 2.0 - 1.0;
    let furthest = min(3.5 / params.fog, 60.0);
    let ground = select(1000.0, -eye.y / ray.y, ray.y < 0.0);
    let limit = min(ground, furthest);
    var cell = floor(eye.xz);
    var far = 0.0;
    var hit = 0; // 1 is a wall across the street, 2 one along it, 3 a roof
    var tall = 0.0;
    for (var i = 0; i < 90; i++) {
        tall = tower(cell);
        // Above all that could be there, only the sky is left.
        let height = eye.y + ray.y * far;
        if far > limit || (ray.y > 0.0 && height > (3.8 + params.rise) * params.height) {
            break;
        }
        if tall > 0.0 {
            let near_side = (cell + select(vec2f(1.0 - GAP), vec2f(GAP), forward > vec2f(0.5)) - eye.xz) / flat_ray;
            let far_side = (cell + select(vec2f(GAP), vec2f(1.0 - GAP), forward > vec2f(0.5)) - eye.xz) / flat_ray;
            let enter = max(near_side.x, near_side.y);
            let leave = min(far_side.x, far_side.y);
            if enter < leave && enter > 0.0 {
                if eye.y + ray.y * enter < tall {
                    hit = select(1, 2, near_side.x > near_side.y);
                    far = enter;
                    break;
                }
                let roof = (tall - eye.y) / ray.y;
                if ray.y < 0.0 && roof < leave {
                    hit = 3;
                    far = roof;
                    break;
                }
            }
        }
        let next = (cell + forward - eye.xz) / flat_ray;
        far = min(next.x, next.y);
        cell += way * select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), next.x < next.y);
    }
    if far > limit {
        hit = 0;
        far = limit;
    }
    if far >= furthest || (hit == 0 && ground > furthest) {
        return sky(b);
    }

    let at = eye + ray * far;
    let pixel = far * 2.0 / (u.resolution.y * FOCAL);
    // `beat` fades at a known rate, which tells how long ago the beat was. Its light
    // races away down the street.
    let ago = -log(max(u.beat, 0.0001)) / 5.0;
    let front = at.z - eye.z - ago * 24.0;
    let beat = 1.0 + params.pulse * 2.0 * exp(-front * front * 0.25) * smoothstep(1.2, 0.6, ago);

    let id = block(cell);
    let edges = palette(params.hue + 0.12 * (hash(id + 77.0) - 0.5));
    let inside = at.xz - cell - 0.5;
    let margin = 0.5 - GAP - abs(inside); // how far from the edges of the tower
    var light = vec3f(0.0);
    if hit == 0 {
        // Streets, with a line along the edge of every block. Looking along them,
        // pixels are long.
        let grid = abs(fract(at.xz * 2.0 + 0.5) - 0.5) * 0.5;
        let long = pixel / max(-ray.y, 0.02);
        let lines = tube(grid.x, pixel) + tube(grid.y, long);
        light = palette(params.hue - 0.33) * lines * 0.75 * params.neon * beat;
    } else if hit == 3 {
        light = edges * tube(min(margin.x, margin.y), pixel * 1.5) * params.neon;
    } else {
        let along = select(inside.x, inside.y, hit == 2);
        let edge = min(select(margin.x, margin.y, hit == 2), tall - at.y);
        // Up to where its pitch reaches, the windows are brighter.
        let level = loudness(id);
        let w = vec2f((along + 0.5) * 7.0, at.y * STOREYS);
        let storey = floor(w.y);
        let pick = hash(floor(w) + id * 9.0 + 50.0 * f32(hit));
        let pane = vec2f(0.32, 0.27) - abs(fract(w) - 0.5);
        let soft = pixel * STOREYS + 0.02;
        let shape = smoothstep(-soft, soft, pane.x) * smoothstep(-soft, soft, pane.y);
        // Too small to see, they become an even light.
        let shown = mix(shape, 0.3, smoothstep(0.15, 0.5, pixel * STOREYS));
        let lit = mix(step(pick, params.windows), params.windows, smoothstep(0.25, 0.7, pixel * STOREYS));
        let reached = smoothstep(0.5, -0.5, storey - level * tall * STOREYS * 1.2);
        let tone = params.hue + 0.5 + 0.4 * (hash(id + 5.0) - 0.5);
        light = palette(tone) * shown * lit * (0.3 + 1.1 * reached);
        light += edges * tube(edge, pixel) * params.neon;
        light += edges * 0.02;
    }
    // Things fade into the haze first, and only the furthest let the sky through.
    light = mix(haze(b), light, exp(-far * params.fog));
    let clear = smoothstep(furthest * 0.6, furthest, far);
    if clear > 0.0 {
        light = mix(light, sky(b), clear);
    }
    return light;
}
