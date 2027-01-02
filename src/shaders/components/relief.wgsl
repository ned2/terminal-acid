// Relief (operator): the picture beaten out of a sheet of metal and enamelled, under a
// lamp that goes around it. Kicks ring through the plate.

struct Params {
    height: f32, // slider: Height, 0 to 2, step 0.1, default 1, follows bass +0.2
    soft: f32,   // slider: Softness, 0 to 1, step 0.05, default 0.4
    speed: f32,  // slider: Lamp orbit, -2 to 2, step 0.1, default 0.3
    lamp: f32,   // slider: Lamp height, 0.1 to 1.5, step 0.05, default 0.45
    light: f32,  // slider: Lamp light, 0 to 3, step 0.1, default 1
    polish: f32, // slider: Polish, 0 to 1, step 0.05, default 0.6
    hammer: f32, // slider: Hammered, 0 to 1, step 0.05, default 0.35
    ring: f32,   // slider: Ringing, 0 to 1, step 0.05, default 0.5
    hue: f32,    // slider: Metal, 0 to 1, step 0.01, default 0.08
    enamel: f32, // slider: Enamel, 0 to 1, step 0.05, default 0.6
    inlay: f32,  // slider: Own light, 0 to 1, step 0.05, default 0.35
};

const LOOKS: i32 = 16;
const TURN: f32 = 2.3999632; // the angle between two seeds of a sunflower

// How much of the plate is raised here. Brightness has no upper limit, but this has.
fn raised(p: vec2f) -> f32 {
    let b = bright(under(p));
    return b / (0.35 + b);
}

// How high it is in z, and how steeply it rises in xy, from many looks around.
fn ground(p: vec2f, wide: f32) -> vec3f {
    var sum = vec3f(0.0);
    var all = 0.0;
    var spread = 0.0;
    for (var i = 0; i < LOOKS; i++) {
        let r = sqrt((f32(i) + 0.5) / f32(LOOKS)) * 2.2;
        let o = vec2f(cos(f32(i) * TURN), sin(f32(i) * TURN)) * r;
        let w = exp(-0.5 * r * r);
        let h = raised(p + o * wide) * w;
        sum += vec3f(o * h / wide, h);
        all += w;
        spread += 0.5 * r * r * w;
    }
    // The root makes things round, like something blown up from below.
    let h = sqrt(0.0004 + sum.z / all);
    return vec3f(sum.xy / spread / (2.0 * h), h);
}

// Which way the plate leans in the dimple of the hammer that is here.
fn dimple(p: vec2f) -> vec2f {
    let g = p * 9.0;
    var first = 9.0;
    var second = 9.0;
    var lean = vec2f(0.0);
    for (var i = 0; i < 9; i++) {
        let c = vec2i(floor(g)) + vec2i(i % 3, i / 3) - 1;
        let o = scatter(vec3i(c, 3));
        let to = vec2f(c) + 0.15 + 0.7 * vec2f(o, fract(o * 61.7)) - g;
        let d = length(to);
        if d < first {
            second = first;
            first = d;
            lean = to;
        } else {
            second = min(second, d);
        }
    }
    return lean * smoothstep(0.0, 0.25, second - first);
}

fn part(p: vec2f) -> vec3f {
    let here = ground(p, mix(0.008, 0.035, params.soft));
    let h = here.z;
    let figure = smoothstep(0.05, 0.4, h); // and not the bare plate

    var slope = here.xy * params.height * 0.16 + dimple(p) * params.hammer * 0.3;
    // The bass of the last second runs outwards.
    let r = length(p);
    let loud = echo(0.05, r / 1.6);
    let swing = sin((r * 4.0 - fract(u.clock * 3.0)) * 2.0 * PI);
    slope += p / max(r, 0.01) * params.ring * 0.35 * loud * loud * swing * smoothstep(0.0, 0.2, r);

    let lamp = vec3f(1.1 * cos(me.phase), 0.8 * sin(me.phase), params.lamp);
    let n = normalize(vec3f(-slope, 1.0));
    let l = normalize(lamp - vec3f(p, 0.0));
    let eye = normalize(vec3f(-p * 0.3, 1.0));

    // What is higher nearby, on the side of the lamp, throws a shadow.
    var block = 0.0;
    for (var i = 1; i <= 5; i++) {
        let t = 0.004 + 0.019 * f32(i);
        block += raised(p + normalize(l.xy) * t) * (1.0 - f32(i) / 6.0) * 0.4;
    }
    let shade = exp(-max(block - h * 0.8, 0.0) * 2.5 * params.height);

    let sharp = exp2(3.0 + 6.0 * params.polish);
    let glint = pow(max(dot(n, normalize(l + eye)), 0.0), sharp) * (sharp + 8.0) / 40.0 * shade;
    let glow = max(dot(n, l), 0.0) * (0.35 + 0.65 * shade);
    // The metal also mirrors a dim room, with light from above and below.
    let m = reflect(-eye, n).y;
    let room = smoothstep(0.1, 0.5, m) * 0.25 + smoothstep(0.15, 0.6, -m) * 0.5;

    // Enamel has the colour of the picture, however dark that is.
    var near = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        let a = f32(i) * TURN;
        near += under(p + vec2f(cos(a), sin(a)) * 0.02 * sqrt(f32(i) + 0.5)) * 0.25;
    }
    let pure = near / max(max(near.r, max(near.g, near.b)), 0.02);
    let metal = mix(vec3f(0.95, 0.9, 0.85), palette(params.hue), 0.45);
    let colour = mix(metal, pure * 1.2, params.enamel * smoothstep(0.0, 0.05, bright(near)));

    let away = lamp.xy - p;
    let lit = (glow * mix(0.07, 0.3, figure) + glint * mix(0.02, 0.6, figure)) / (0.5 + dot(away, away));
    return colour * (lit + room * (0.06 + h * figure)) * params.light + under(p) * params.inlay;
}
