// Shaft (operator): puts the picture on the walls of a long shaft, and flies
// through it.

struct Params {
    speed: f32,  // slider: Fly, -4 to 4, step 0.1, default 0.4, follows bass +0.1
    bend: f32,   // slider: Bends, 0 to 2, step 0.1, default 1
    bank: f32,   // slider: Banking, 0 to 1, step 0.05, default 0.3
    square: f32, // slider: Square, 0 to 1, step 0.05, default 1
    count: f32,  // slider: Pictures, 1 to 4, step 1, default 1
    fog: f32,    // slider: Fog, 0.02 to 0.4, step 0.02, default 0.1
    pulse: f32,  // slider: Beat light, 0 to 3, step 0.1, default 0.6
    within: f32, // slider: Shaft within, 0 to 1, step 0.05, default 0
};

// How far the walls are from the middle, in any direction, is 1.
fn from_middle(q: vec2f) -> f32 {
    return mix(length(q), max(abs(q.x), abs(q.y)), params.square);
}

fn part(p: vec2f) -> vec3f {
    let z = journey(me.phase * 3.0);
    let bend = vec2f(params.bend);
    let c = flying(z, bend, params.bank);
    let ray = ray_through(p, c);

    // The way ahead is steep where it bends, so small steps are safer.
    let careful = 0.85 / (1.0 + 0.25 * params.bend);
    let furthest = min(4.0 / params.fog, 50.0);
    var far = 0.0;
    var at = c.eye;
    for (var i = 0; i < 48; i++) {
        at = c.eye + ray * far;
        let room = 1.0 - from_middle(at.xy - course(at.z) * bend);
        if room < 0.003 || far > furthest {
            break;
        }
        far += room * careful;
    }

    // Which of the four walls, and where on it from -1 to 1. Every other one is
    // mirrored, so that they meet at the corners.
    let q = at.xy - course(at.z) * bend;
    let wall = round(atan2(q.y, q.x) / (0.5 * PI));
    let faced = rotate(q, -wall * 0.5 * PI);
    let across = mix(atan2(faced.y, faced.x) / (0.25 * PI), faced.y / max(faced.x, 0.001), params.square);
    let side = across * select(1.0, -1.0, abs(wall) % 2.0 > 0.5);
    let scale = 0.9 * params.count; // LOOP must hold an even number of pictures

    // A pixel covers a long stretch of a far wall, so blend some of it.
    let stretch = min(far * far * 2.0 / u.resolution.y, 2.0);
    var light = vec3f(0.0);
    for (var i = -2; i <= 2; i++) {
        light += under(vec2f(side, at.z + f32(i) * 0.2 * stretch) * scale) * 0.2;
    }

    // `beat` fades at a known rate, which tells how long ago the beat was. Its light
    // races away along the walls.
    let ago = -log(max(u.beat, 0.0001)) / 5.0;
    let front = far - ago * 22.0;
    light *= 1.0 + params.pulse * exp(-front * front * 0.35) * smoothstep(1.2, 0.6, ago);
    light *= exp(-far * params.fog) * (1.0 + 3.0 * params.fog);

    // Far ahead, a window shows all this again.
    const WINDOW: f32 = 6.0;
    if params.within > 0.0 && ray.z > 0.0 {
        let there = c.eye + ray * WINDOW / ray.z;
        let w = there.xy - course(there.z) * bend;
        if far * ray.z > WINDOW {
            light = mix(light, before(w), params.within * smoothstep(1.0, 0.93, from_middle(w)));
        }
    }
    return light;
}
