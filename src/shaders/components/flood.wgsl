// Flood (operator): the picture stands in dark water. Kicks send rings across it, and
// high sounds rain on it.

struct Params {
    level: f32, // slider: Level, -1 to 1, step 0.05, default -0.15
    film: f32,  // slider: Shallow, 0 to 1, step 0.05, default 0.35
    chop: f32,  // slider: Chop, 0 to 1, step 0.05, default 0.3
    smear: f32, // slider: Smear, 0 to 1, step 0.05, default 0.6
    rings: f32, // slider: Rings, 0 to 2, step 0.1, default 1
    rain: f32,  // slider: Rain, 0 to 1, step 0.05, default 0.2, follows treble +0.4
    shine: f32, // slider: Shine, 0 to 2, step 0.1, default 0.9
    speed: f32, // slider: Flow, -2 to 2, step 0.1, default 0.5
};
// The eye looks over flat water, which turns light back by its slope. Waves too fine
// to see can't be drawn one by one, so they smear what they turn back instead.

const HIGH: f32 = 0.55; // of the eye over the water

// The slope of a train of waves. What is too fine to see is added to `lost`.
fn swell(w: vec2f, way: vec2f, many: f32, high: f32, pixel: vec2f, lost: ptr<function, f32>) -> vec2f {
    let dir = normalize(way);
    let keep = exp(-0.5 * many * many * dot(dir * dir, pixel * pixel));
    *lost += high * high * 0.5 * (1.0 - keep * keep);
    return dir * high * keep * cos(dot(w, dir) * many - sqrt(many * 3.0) * me.phase * 2.0);
}

// Every kick of the last seconds is a ring, as far out as it has had time for.
fn ring(w: vec2f, middle: vec2f, pitch: f32, pixel: vec2f, lost: ptr<function, f32>) -> vec2f {
    const MANY: f32 = 11.0;
    const SPEED: f32 = 1.3;
    let off = w - middle;
    let r = max(length(off), 0.001);
    let loud = echo(pitch, r / SPEED);
    let high = params.rings * 0.75 * loud * loud / (1.0 + 0.5 * r) * smoothstep(0.0, 0.15, r);
    let keep = exp(-0.5 * MANY * MANY * dot(off * off, pixel * pixel) / (r * r));
    *lost += high * high * 0.5 * (1.0 - keep * keep);
    return off / r * high * keep * cos((r - u.time * SPEED) * MANY);
}

// One drop after another in each square, which it never leaves.
fn drops(w: vec2f, salt: i32, pixel: vec2f) -> vec2f {
    let g = w * (2.2 + 1.1 * f32(salt)) + f32(salt) * 7.3;
    let cell = vec3i(vec2i(floor(g)), salt);
    let t = u.time * 1.4 + 9.0 * scatter(cell);
    let n = i32(floor(t));
    // More rain is more drops. Each keeps its size from when it fell, more or less.
    let wet = smoothstep(0.0, 0.15, params.rain - scatter(cell + vec3i(n, n * 7, 31)));
    let at = fract(g) - 0.3 - 0.4 * vec2f(scatter(cell + vec3i(n, 1, 5)), scatter(cell + vec3i(1, n, 9)));
    let r = length(at);
    let age = fract(t);
    let edge = (r - age * 0.3) * 24.0;
    let fine = 1.0 - smoothstep(0.02, 0.08, pixel.y * 2.2);
    return at / max(r, 0.01) * 0.5 * sin(edge * 2.0) * exp(-edge * edge * 0.5) * (1.0 - age) * fine * wet;
}

fn part(p: vec2f) -> vec3f {
    let line = -params.level;
    let down = p.y - line;
    if down < 0.0 {
        return under(p);
    }
    let d = max(down, 0.004);
    let far = HIGH / d;
    let w = vec2f(p.x * far, far); // on the water, across and ahead
    let pixel = vec2f(far, far * far / HIGH) * 1.4 / u.resolution.y;

    var lost = 0.0;
    var slope = swell(w, vec2f(0.3, 1.0), 5.0, 0.1, pixel, &lost)
        + swell(w, vec2f(-0.7, 1.0), 8.3, 0.09, pixel, &lost)
        + swell(w, vec2f(0.9, 0.5), 13.1, 0.08, pixel, &lost)
        + swell(w, vec2f(-0.2, 1.0), 23.7, 0.07, pixel, &lost);
    slope *= params.chop;
    lost *= params.chop * params.chop;
    slope += ring(w, vec2f(-0.35, 1.25), 0.05, pixel, &lost) + ring(w, vec2f(0.75, 1.9), 0.3, pixel, &lost);
    if params.rain > 0.0 {
        slope += drops(w, 0, pixel) + drops(w, 1, pixel);
    }

    // To the side, a slope moves things less the flatter the eye looks. So lights on
    // water are drawn out into columns.
    let turned = 2.0 * vec2f(d * slope.x, slope.y);
    let up = abs(d - turned.y * 0.35);
    let wide = 0.7 * sqrt(lost) + params.smear * 0.22 * smoothstep(0.0, 0.5, d + 0.1);
    var back = vec3f(0.0);
    var all = 0.0;
    for (var i = -3; i <= 3; i++) {
        let o = f32(i) / 3.0;
        let weight = exp(-2.0 * o * o);
        back += under(vec2f(p.x + turned.x, line - abs(up + o * wide * 1.3))) * weight;
        all += weight;
    }
    back = mix(back / all * 1.2, under(vec2f(p.x + turned.x, line - up)), 0.12);

    // Water is more of a mirror further away, and lets you see into it nearby.
    let mirror = 0.3 + 0.7 * pow(1.0 - min(d, 1.0), 3.0);
    let bed = under(p + turned * vec2f(0.15, 0.045)) * params.film * (1.0 - 0.5 * mirror);
    let edge = exp(-down * 140.0) * bright(under(vec2f(p.x, line - 0.01)));
    return back * mirror * params.shine + bed + edge * vec3f(0.6, 0.8, 1.0);
}
