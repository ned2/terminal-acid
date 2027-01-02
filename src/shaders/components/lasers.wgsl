// Lasers (source): fans of light that sweep through drifting haze, and cross over
// into new shapes every few beats.

struct Params {
    count: f32,  // slider: Projectors, 1 to 8, step 1, default 5
    beams: f32,  // slider: Beams, 1 to 24, step 1, default 9
    spread: f32, // slider: Spread, 0.1 to 2, step 0.1, default 1
    sweep: f32,  // slider: Sweep, 0 to 2, step 0.1, default 1
    every: f32,  // slider: Beats per shape, 4 to 16, step 4, default 8
    height: f32, // slider: Height, -1 to 2, step 0.1, default 1.1
    far: f32,    // slider: Distance, 2 to 12, step 0.5, default 5
    sheet: f32,  // slider: Sheets, 0 to 1, step 0.05, default 0.15
    haze: f32,   // slider: Haze, 0 to 1, step 0.05, default 0.7
    width: f32,  // slider: Thickness, 0.2 to 4, step 0.1, default 1
    tunnel: f32, // slider: Tunnel, 0 to 1, step 0.05, default 0, follows drop +1.0
    pitch: f32,  // slider: Pitch glow, 0 to 3, step 0.1, default 1.5
    pulse: f32,  // slider: Beat light, 0 to 3, step 0.1, default 1
    bright: f32, // slider: Brightness, 0 to 3, step 0.1, default 1
    hue: f32,    // slider: Colour, 0 to 1, step 0.01, default 0.42
    range: f32,  // slider: Colour range, 0 to 1, step 0.05, default 0.5
};
// The eye is at 0, and looks along z. A fan is flat, so a ray meets it once, and the
// place on it says how near the beams are. So they cost the same however many there
// are, and haze can drift between them.

// How a fan is held: to the side, down, and leaning, and how wide it is.
fn shape(which: i32, where_: f32, swing: f32, sway: f32) -> vec4f {
    let side = sign(where_);
    switch which {
        // A ceiling and a floor, which tilt.
        case 0: {
            let low = step(0.4, abs(where_));
            return vec4f(where_ * 0.3 + sway * 0.1, mix(0.0, 0.5, low) + 0.08 * swing, 0.12 * sway, 1.5);
        }
        // Upright, and crossing in the middle.
        case 1: { return vec4f(-where_ * (0.55 + 0.35 * swing), 0.35, 0.5 * PI, 0.8); }
        // Low, across the floor.
        case 2: { return vec4f(-where_ * 0.4 + 0.3 * sway, 0.55 + 0.12 * swing, 0.1 * sway, 1.2); }
        // All the same way, like a wiper.
        case 3: { return vec4f(0.75 * sway, 0.3, 0.5 * PI + 0.3 * swing, 0.6); }
        // Leaning outwards like wings.
        case 4: { return vec4f(where_ * 0.5, 0.3 + 0.15 * swing, side * (0.75 + 0.35 * sway), 1.1); }
        // Opening upwards.
        default: { return vec4f(where_ * (0.5 + 0.3 * swing), -0.25, side * 1.1, 0.9); }
    }
}

// One of the first three and one of the others in turn, so never the same again.
fn pick(turn: i32) -> i32 {
    return i32(scatter(vec3i(turn, 1, 0)) * 3.0) + 3 * (turn & 1);
}

// Light from equal beams at whole numbers, where `s` is how thick they are.
fn comb(x: f32, s: f32) -> f32 {
    if s < 0.4 {
        let d = (fract(x) - vec2f(0.0, 1.0)) / s;
        return exp(-d.x * d.x) + exp(-d.y * d.y);
    }
    return s * sqrt(PI) * (1.0 + 2.0 * exp(-PI * PI * s * s) * cos(2.0 * PI * x));
}

fn smoke(at: vec3f) -> f32 {
    let drift = vec3f(0.13, -0.05, 0.21) * u.time;
    let n = 0.65 * noise(at * 1.1 + drift) + 0.35 * noise(at * 2.7 + drift * 1.7 + 9.0);
    return mix(1.0, 2.6 * smoothstep(0.25, 0.85, n), params.haze);
}

// What a ray sees where it goes through some beams at `at`, which is `far` from
// where they start, if `x` counts the beams and `gap` is the space between them.
fn beams(x: f32, gap: f32, far: f32, slant: f32, beam: vec3f, ray: vec3f, pixel: f32, sheet: f32) -> f32 {
    // Seen from the front, a beam is brighter.
    let across = max(length(cross(beam, ray)), 0.12);
    let thin = 0.011 * params.width;
    let wide = sqrt(thin * thin + pixel * pixel);
    let s = wide * across / (gap * slant);
    let soft = sqrt(s * s + sheet * sheet * 0.5);
    let core = comb(x, soft) * sqrt(s / soft) * thin / wide;
    let glow = comb(x, sqrt(s * s * 25.0 + 0.0004)) * 0.1;
    let front = (far - since_beat() * 11.0) * 0.9;
    let lit = 1.0 + params.pulse * 1.2 * exp(-front * front);
    return (core + glow) / across * lit * exp(-far * 0.06) * 0.5;
}

fn loud(part: f32) -> f32 {
    return 0.4 + params.pitch * spectrum(0.04 + 0.8 * part, 0);
}

fn part(p: vec2f) -> vec3f {
    let ray = normalize(vec3f(p, FOCAL));
    let tunnel = smoothstep(0.0, 0.6, params.tunnel);
    var light = vec3f(0.0);

    let turn = floor(u.clock / params.every);
    let into = smoothstep(0.0, 1.0, u.clock - turn * params.every);
    let calm = 1.0 - 2.4 * into * (1.0 - into); // dimmer on the way, as it goes fast
    let now = pick(i32(turn));
    // Before the first turn comes the last one before the clock started again.
    let last = pick(i32(select(turn, ceil(960.0 / params.every), turn < 1.0)) - 1);

    let n = i32(params.count);
    for (var i = 0; i < n && tunnel < 1.0; i++) {
        // From -1 on the left to 1 on the right. Both sides do the same, mirrored.
        let where_ = select(0.0001, (2.0 * f32(i) - f32(n - 1)) / f32(max(n - 1, 1)), n > 1);
        let time = u.clock * PI / 4.0 - abs(where_) * 0.9;
        let swing = sin(time) * params.sweep;
        let sway = sin(time * 0.5) * params.sweep;
        let held = mix(shape(last, where_, swing, sway), shape(now, where_, swing, sway), into);

        let start = vec3f(where_ * params.far * 0.5, -params.height, params.far);
        let ahead = vec3f(sin(held.x) * cos(held.y), sin(held.y), -cos(held.x) * cos(held.y));
        let level = vec3f(cos(held.x), 0.0, sin(held.x));
        let side = level * cos(held.z) + cross(ahead, level) * sin(held.z);
        let normal = cross(ahead, side);

        // A glint where it comes from.
        let lens = length(p - start.xy / start.z * FOCAL);
        let tone = palette(params.hue + params.range * (abs(where_) - 0.5));
        light += (tone + 0.3) * 0.012 / (lens + 0.012) * smoothstep(0.35, 0.0, lens) * 0.5;

        let slant = dot(normal, ray);
        let t = dot(start, normal) / select(slant, 0.0001, abs(slant) < 0.0001);
        if t <= 0.0 || t > 60.0 {
            continue;
        }
        let at = ray * t - start;
        let far = length(at);
        let angle = atan2(dot(at, side), dot(at, ahead));
        let gap = held.w * params.spread / max(params.beams - 1.0, 1.0);
        let x = angle / gap + 0.5 * (params.beams - 1.0);
        let inside = smoothstep(-1.0, -0.1, x) * smoothstep(params.beams, params.beams - 0.9, x);
        if inside <= 0.0 {
            continue;
        }
        // With the eye right in the fan, it would light up the whole screen.
        let clear = smoothstep(0.03, 0.4, abs(dot(start, normal))) * calm;
        let pixel = t * 2.0 / (u.resolution.y * FOCAL);
        let seen = beams(x, gap * far, far, max(abs(slant), 0.03), at / far, ray, pixel, params.sheet);
        light += tone * seen * inside * clear * smoke(ray * t) * loud((x + 0.5) / params.beams);
    }
    light *= 1.0 - tunnel;

    // A cone of beams all round you.
    if tunnel > 0.0 {
        let start = vec3f(0.0, -0.25 * params.height, params.far * 1.6);
        let sweep = 0.12 * sin(u.clock * PI / 4.0) * params.sweep;
        let ahead = normalize(vec3f(0.05 * sweep, 0.03, -1.0));
        let wide = (0.16 + 0.1 * params.spread + 0.5 * sweep * 0.3) * tunnel;
        let c2 = cos(wide) * cos(wide);
        let ra = dot(ray, ahead);
        let sa = dot(-start, ahead);
        let a = ra * ra - c2;
        let b = ra * sa - c2 * dot(ray, -start);
        let c = sa * sa - c2 * dot(start, start);
        let root = b * b - a * c;
        let many = params.beams * 2.0;
        let level = normalize(cross(vec3f(0.0, 1.0, 0.0), ahead));
        let below = cross(ahead, level);
        for (var k = -1.0; k < 2.0 && root > 0.0; k += 2.0) {
            let t = (-b + k * sqrt(root)) / a;
            let at = ray * t - start;
            let far = length(at);
            if t <= 0.0 || t > 60.0 || dot(at, ahead) < 0.0 {
                continue;
            }
            let turned = atan2(dot(at, below), dot(at, level)) / (2.0 * PI);
            let x = (turned + u.clock / 32.0) * many;
            let out = normalize(level * cos(turned * 2.0 * PI) + below * sin(turned * 2.0 * PI));
            let normal = out * cos(wide) - ahead * sin(wide);
            let gap = far * sin(wide) * 2.0 * PI / many;
            let pixel = t * 2.0 / (u.resolution.y * FOCAL);
            let seen = beams(x, gap, far, max(abs(dot(normal, ray)), 0.05), at / far, ray, pixel, max(params.sheet, 0.6));
            let side_on = abs(fract(x / many + 0.25) * 2.0 - 1.0);
            let tone = palette(params.hue + params.range * (side_on - 0.5));
            light += tone * seen * smoke(ray * t) * loud(side_on) * tunnel * 2.0;
        }
    }
    light *= params.bright;
    // The brightest parts burn white.
    let most = max(light.r, max(light.g, light.b));
    return under(p) + light + 0.25 * max(most - 1.0, 0.0);
}
