// Jellyfish (source): see-through bells that squeeze on the beat and trail long
// tentacles, which the sound runs down.

struct Params {
    count: f32,     // slider: How many, 1 to 12, step 1, default 7
    size: f32,      // slider: Size, 0.1 to 1, step 0.05, default 0.45
    speed: f32,     // slider: Swim, 0 to 3, step 0.1, default 0.4, follows bass +0.1
    squeeze: f32,   // slider: Squeeze, 0 to 1, step 0.05, default 0.7
    tentacles: f32, // slider: Tentacles, 0 to 24, step 1, default 12
    long: f32,      // slider: Length, 0.5 to 5, step 0.1, default 2.6
    sway: f32,      // slider: Sway, 0 to 2, step 0.1, default 1
    shiver: f32,    // slider: Shiver, 0 to 1, step 0.05, default 0.1, follows treble +0.3
    pitch: f32,     // slider: Pitch glow, 0 to 4, step 0.1, default 2
    clear: f32,     // slider: See-through, 0 to 1, step 0.05, default 0.6
    glow: f32,      // slider: Glow, 0 to 2, step 0.1, default 0.8
    hue: f32,       // slider: Colour, 0 to 1, step 0.01, default 0.3
    range: f32,     // slider: Colour range, 0 to 1, step 0.05, default 0.3
};
// A bell is the top of a thin ball. Its skin never stretches, so when it opens less
// wide the ball is bigger. Both of its walls are seen, and the sides shine, as there
// the skin is seen along its length.

struct Jelly {
    at: vec2f,
    size: f32,
    near: f32,  // from 0 to 1
    own: f32,   // for anything that it does in its own way
    late: f32,  // which beat it squeezes on
};

// How far it is closed, so many beats ago: quick to close, on the beat, slower to
// open, and then it rests.
fn closed(j: Jelly, ago: f32) -> f32 {
    let c = fract((u.clock - ago) * 0.5 + j.late);
    return (smoothstep(0.8, 1.0, c) + 1.0 - smoothstep(0.0, 0.35, c)) * params.squeeze;
}

// How much of the ball there is, as an angle from the top.
fn opening(shut: f32) -> f32 {
    return mix(1.3, 2.0, shut);
}

fn leaning(j: Jelly, ago: f32) -> f32 {
    let t = u.time - ago;
    return params.sway * (0.22 * sin(t * 0.43 + j.own * 40.0) + 0.1 * sin(t * 0.71 + j.own * 70.0));
}

const SKIN: f32 = 1.5; // from the top of a bell to its edge

fn find(i: i32, n: i32) -> Jelly {
    var j: Jelly;
    j.own = scatter(vec3i(i, 7, 1));
    j.late = 0.5 * f32(i % 2) + 0.05 * j.own;
    let c = fract(u.clock * 0.5 + j.late);
    let surge = 0.12 * params.squeeze * sin(2.0 * PI * c);
    if n == 1 {
        j.size = params.size * 1.3;
        j.near = 1.0;
        j.at = vec2f(0.1 * sin(u.time * 0.2), -0.35 - surge * j.size + 0.05 * sin(u.time * 0.31));
        return j;
    }
    j.near = f32(i) / f32(n - 1);
    j.size = params.size * mix(0.4, 1.0, j.near);
    // Up from below the picture until the last of it is gone.
    let span = 2.0 + (params.long + 2.5) * j.size;
    let trip = me.phase * 0.35 * mix(0.5, 1.0, j.near) / span + fract(f32(i) * 0.5698 + 0.35);
    let side = fract(f32(i) * 0.7549 + 0.3 * scatter(vec3i(i, i32(floor(trip)), 2)));
    j.at = vec2f((side * 2.0 - 1.0) * 0.85 * aspect().x, 1.0 + 1.2 * j.size - fract(trip) * span);
    j.at.x += 0.15 * j.size * sin(u.time * 0.27 + j.own * 20.0);
    j.at.y -= surge * j.size;
    return j;
}

// The sound at a pitch, as it was when it set off from the top of the tentacle.
fn heard(pitch: f32, down: f32) -> f32 {
    let row = max(down - u.scroll, 0.0);
    let i = i32(row);
    return mix(spectrum(pitch, i), spectrum(pitch, i + 1), fract(row));
}

// How far to the side everything that hangs is, at `s` from the top.
fn trailing(j: Jelly, s: f32, group: f32) -> f32 {
    let lag = (leaning(j, 0.0) - leaning(j, s * 0.9)) * s * 1.2;
    let wave = sin(s * 2.4 - u.time * 1.3 + group * 2.1 + j.own * 30.0) * 0.1 * s;
    return lag + wave * params.sway;
}

fn part(p: vec2f) -> vec3f {
    var light = under(p);
    let n = i32(params.count);
    for (var i = 0; i < n; i++) {
        let j = find(i, n);
        let out = (p - j.at) / j.size;
        if abs(out.x) > 1.4 + 0.5 * params.long * params.sway || out.y < -1.4 || out.y > params.long + 1.8 {
            continue;
        }
        let pixel = 2.0 / (u.resolution.y * j.size);
        let lean = leaning(j, 0.0);
        var q = rotate(out, -lean);
        q.y = -q.y; // up is above 0 from here on

        let shut = closed(j, 0.0);
        let most = opening(shut);
        let ball = SKIN / most;
        // It is tipped towards the eye or away, so the edge is an ellipse.
        let tip = 0.3 + 0.25 * sin(u.time * 0.23 + j.own * 50.0);
        let axis = vec3f(0.0, cos(tip), -sin(tip));
        let beside = vec3f(0.0, sin(tip), cos(tip));
        let middle = vec2f(0.0, 0.55 - ball * cos(tip));
        let hue = params.hue + params.range * (j.own - 0.5);
        let dim = mix(0.45, 1.1, j.near);

        var bell = vec3f(0.0);
        var cover = 0.0;
        let r = q - middle;
        let inside = ball * ball - dot(r, r);
        if inside > 0.0 {
            for (var wall = -1.0; wall < 2.0; wall += 2.0) {
                let hit = vec3f(r, wall * sqrt(inside)) / ball;
                let down = acos(clamp(dot(hit, axis), -1.0, 1.0));
                let round_it = atan2(dot(hit, beside), hit.x);
                let edge = most * (1.0 + 0.025 * cos(round_it * 16.0));
                let v = down / edge; // 0 at the top, 1 at the edge
                let soft = pixel / SKIN * 1.5 + 0.004;
                let there = smoothstep(1.0 + soft, 1.0 - soft, v) * smoothstep(0.0, 4.0 * pixel, ball - length(r));
                if there <= 0.0 {
                    continue;
                }
                let skin = 1.0 / sqrt(hit.z * hit.z + 0.03);
                let ribs = pow(0.5 + 0.5 * cos(round_it * 16.0), 8.0) * smoothstep(0.35, 0.7, v);
                let rim = exp(-pow((1.0 - v) / 0.035, 2.0));
                // Four horseshoes near the top.
                let quarter = (fract(round_it / (0.5 * PI)) - 0.5) * 0.5 * PI;
                let shoe = vec2f(v * cos(quarter) - 0.3, v * sin(quarter));
                let open = smoothstep(-0.11, -0.05, shoe.x);
                let shoes = exp(-pow((length(shoe) - 0.12) / 0.035, 2.0)) * open;
                let tone = palette(hue + 0.12 * v);
                bell += there * (tone * (0.075 * skin + 0.1 * ribs + 0.35 * rim * (1.0 + shut))
                    + palette(hue - 0.14) * shoes * 0.4);
                cover = max(cover, there);
            }
        }
        light *= 1.0 - cover * (1.0 - params.clear);

        // What hangs from it, which does what the bell did a moment ago.
        var strands = vec3f(0.0);
        let level = middle.y + ball * cos(most) * cos(tip);
        let s = level - q.y;
        if s > -0.5 && s < params.long + 0.3 {
            let t = max(s, 0.0);
            let was = opening(closed(j, t * 0.45));
            let root = SKIN / was * sin(was);
            let each = PI / max(params.tentacles * 0.5, 1.0);
            for (var group = 0; group < 2 && params.tentacles > 0.0; group++) {
                // One half hangs from the front of the edge, the other from the back.
                let front = f32(group) * 2.0 - 1.0;
                let g = f32(group);
                let wide = root * (1.0 - 0.45 * t / (t + 1.5));
                let x = q.x - trailing(j, t, g);
                let bent = asin(clamp(x / wide, -1.0, 1.0));
                let k = clamp(round(bent / each - 0.5 * g), -floor(0.5 * PI / each), floor(0.5 * PI / each - 0.5 * g));
                let around = (k + 0.5 * g) * each;
                let id = scatter(vec3i(i32(k), group, i));
                let start = front * root * cos(around) * sin(tip);
                let gone = s - start;
                let long = params.long * (0.55 + 0.45 * id);
                if gone < 0.0 || gone > long {
                    continue;
                }
                let tremble = params.shiver * 0.06 * sin(t * 17.0 - u.time * 11.0 + id * 40.0) * smoothstep(0.1, 0.8, t);
                let slope = (trailing(j, t + 0.05, g) - trailing(j, t, g)) / 0.05;
                let d = abs(x - wide * sin(around) - tremble) / sqrt(1.0 + slope * slope);
                let sound = heard(0.05 + 0.8 * abs(k + 0.5 * g) * each / (0.5 * PI), gone * 9.0);
                let bright = (0.26 + params.pitch * sound * sound) * (1.0 - smoothstep(0.3 * long, long, gone));
                let line = stroke(d * j.size, 0.012 * j.size) + params.glow * 0.22 * exp(-d * 22.0);
                strands += palette(hue + 0.25 + 0.2 * sound) * line * bright * (0.75 + 0.25 * front);
            }

            // Frilly arms from the middle.
            let arms = 0.8 * params.long;
            let down = (0.45 - q.y) / arms;
            if down > 0.0 && down < 1.0 {
                let hang = 0.45 - q.y;
                for (var k = 0; k < 4; k++) {
                    let f = f32(k) - 1.5;
                    let x = q.x - trailing(j, hang * 0.8, 3.0 + f) - f * (0.03 + 0.16 * down);
                    let half = (0.05 + 0.13 * smoothstep(0.0, 0.35, down)) * (1.0 - 0.7 * down);
                    let a = x / half;
                    if abs(a) < 1.0 {
                        let fold = cos(a * 3.0 + 1.8 * sin(hang * 7.0 - u.time * 1.1 + f * 2.0) + a * sin(hang * 16.0 + f) + f * 2.0);
                        let ruffle = 0.05 / sqrt(fold * fold + 0.05);
                        strands += palette(hue - 0.1) * ruffle * (1.0 - a * a) * (1.0 - down) * smoothstep(0.0, 0.12, down) * (1.2 + shut);
                    }
                }
            }
        }
        // A glow inside that lights up as it closes.
        let core = q - vec2f(0.0, 0.25);
        let halo = params.glow * 0.16 * exp(-dot(core, core) * 2.6) * (0.5 + 0.8 * shut);
        light += (bell + strands + palette(hue) * halo) * dim;
    }
    return light;
}
