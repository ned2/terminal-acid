// Seraph (source): a flower of feathers and eyes that never stops opening, and
// looks back.

struct Params {
    size: f32,   // slider: Size, 0.3 to 2.5, step 0.05, default 1.2, follows bass +0.1
    count: f32,  // slider: Feathers, 3 to 16, step 1, default 8
    rings: f32,  // slider: Rings, 2 to 9, step 1, default 6
    speed: f32,  // slider: Opening, -2 to 2, step 0.05, default 0.35
    spin: f32,   // slider: Spin, -1 to 1, step 0.05, default 0.2
    eyes: f32,   // slider: Eyes, 0 to 1, step 0.05, default 0.6
    lids: f32,   // slider: Wide open, 0 to 1, step 0.05, default 0.55, follows beat +0.4
    pupil: f32,  // slider: Pupils, 0 to 1, step 0.05, default 0.3, follows bass +0.4
    veins: f32,  // slider: Veins, 0 to 1, step 0.05, default 0.6
    react: f32,  // slider: Pitch glow, 0 to 3, step 0.1, default 1
    hue: f32,    // slider: Colour, 0 to 1, step 0.01, default 0.78
    range: f32,  // slider: Colour range, 0 to 1, step 0.05, default 0.6
};
// Each ring of feathers is the same shape as the next one in, but larger. They all
// grow until the outermost has faded and a new one has come out from under the eye.

// What covers a point, and with how much light.
struct Paint {
    color: vec3f,
    solid: f32,
};

// How far inside an almond shape a point is: negative outside. It reaches from -1
// to 1 along x, and `tall` up and down.
fn almond(q: vec2f, tall: f32) -> f32 {
    let t = max(tall, 0.02);
    // Where two circles of this radius overlap.
    let radius = (1.0 + t * t) / (2.0 * t);
    return radius - length(vec2f(q.x, abs(q.y) + radius - t));
}

// An eye from -1 to 1 along x. `own` is a number of its own, and `pixel` the size
// of a pixel at this scale.
fn eye(q: vec2f, own: f32, tone: f32, pixel: f32) -> Paint {
    // Each blinks now and then, by itself.
    let clock = u.time * 0.23 + own * 17.0;
    let blink = smoothstep(0.0, 0.025, abs(fract(clock) - 0.5));
    let open = (0.12 + 0.6 * params.lids) * blink;
    let inside = almond(q, open);
    let solid = smoothstep(-pixel, pixel, inside);

    // They all look at the same thing, more or less.
    let look = vec2f(sin(u.time * 0.53 + own), sin(u.time * 0.37 + own * 2.0) * 0.5) * 0.16;
    let at = q - look;
    let r = length(at);
    let iris = 0.5;
    let pupil = iris * (0.2 + 0.6 * params.pupil);
    let threads = 0.6 + 0.4 * sin(turn_of(at) * 2.0 * PI * 24.0 + 5.0 * sin(r * 20.0 + own * 9.0));
    let depth = clamp((r - pupil) / (iris - pupil), 0.0, 1.0);
    var color = palette(tone + 0.5 + 0.3 * depth) * threads * (1.3 - 0.9 * depth * depth);
    color *= smoothstep(-pixel, pixel, r - pupil);
    let white = vec3f(0.75, 0.7, 0.8) * (0.25 + 0.75 * smoothstep(0.0, 0.25, inside));
    color = mix(color, white, smoothstep(-pixel, pixel, r - iris));
    let spark = length(at - vec2f(-0.13, -0.15));
    color += vec3f(1.5) * smoothstep(0.08 + pixel, 0.08 - pixel, spark);
    // A bright line along the lids.
    let lid = exp(-abs(inside) * 30.0);
    return Paint(mix(color, palette(tone + 0.15) * 1.3, lid), max(solid, lid * 0.9));
}

// One ring of feathers, with its tips at 1.
fn feathers(p: vec2f, id: f32, pixel: f32) -> Paint {
    let count = params.count;
    let way = select(-1.0, 1.0, id % 2.0 < 0.5);
    // Every other ring fills the gaps of the last, and turns against it.
    let turned = turn_of(p) + id * 0.5 / count + way * params.spin * me.phase * 0.08;
    let which = floor(turned * count);
    let angle = (fract(turned * count) - 0.5) * 2.0 * PI / count;
    let r = length(p);
    let at = r * vec2f(cos(angle), sin(angle));

    // Wide enough to touch the next one.
    let middle = 0.6;
    let q = (at - vec2f(middle, 0.0)) / (1.0 - middle);
    let tall = min(middle * tan(min(PI / count, 1.2)) / (1.0 - middle) * 1.06, 1.0);
    let inside = almond(q, tall);
    let close = pixel / (1.0 - middle);
    let solid = smoothstep(-close, close, inside);
    if solid <= 0.0 {
        return Paint(vec3f(0.0), 0.0);
    }

    let n = which - count * floor(which / count);
    let own = hash(vec2f(n + 3.0, id * 7.0 + 1.0));
    let pitch = fract(n / count * 3.0 + id * 0.19);
    let level = spectrum(0.05 + 0.7 * pitch, 0);
    let tone = params.hue + params.range * (0.5 * fract(id * 0.381966) + 0.25 * q.x);
    // Barbs run from the spine to the edge, and bands follow the outline.
    let barbs = 0.5 + 0.5 * sin((q.x * 1.3 - abs(q.y) * 1.8) * 26.0);
    let bands = 0.5 + 0.5 * cos(inside * 30.0 / max(tall, 0.2) - me.phase * 4.0);
    let fine = smoothstep(0.12, 0.03, close); // or they would flicker when tiny
    let veins = mix(0.5, barbs * bands + 0.25 * bands, params.veins * fine);
    var color = palette(tone + 0.25 * params.range * bands) * (0.12 + 0.75 * veins);
    color *= 0.6 + params.react * level * 1.2;
    // Darker where it comes out from under the next one in.
    color *= smoothstep(-1.1, 0.2, q.x);
    let rim = smoothstep(0.09, 0.0, inside);
    color = mix(color, palette(tone + 0.33) * (0.7 + 0.5 * params.react * level), rim);

    if own < params.eyes {
        let scale = min(tall * 0.85, 0.42);
        let e = eye((q - vec2f(0.36, 0.0)).yx / scale, own, tone, close / scale);
        color = mix(color, e.color * 1.1, e.solid);
    }
    return Paint(color, solid);
}

fn part(p: vec2f) -> vec3f {
    let pixel = 2.0 / u.resolution.y;
    let size = params.size * (1.0 + 0.03 * sin(u.time * 0.9));
    let count = i32(params.rings + 0.5);
    let r = length(p);
    let heart = size * 0.17;
    // Each ring is this much larger than the one before it.
    let growth = pow(size / heart, 1.0 / f32(count));
    if r > size * growth {
        return under(p);
    }

    var light = vec3f(0.0);
    var left = 1.0; // how much can still be seen past what is in front
    // The eye in the middle, which is rounder and lies on top.
    let here = eye(p / heart, 0.37, params.hue, pixel / heart);
    light += here.color * here.solid * 1.2;
    left *= 1.0 - here.solid;

    // From the smallest ring, in front, to the largest.
    let grown = fract(me.phase);
    let first = floor(me.phase);
    for (var i = 0; i <= count; i++) {
        if left < 0.01 {
            break;
        }
        let far = f32(i) + grown;
        let reach = heart * pow(growth, far);
        if r > reach {
            continue;
        }
        let id = (f32(i) - first) % 1000.0 + 1000.0;
        let shown = smoothstep(0.0, 0.7, far) * smoothstep(0.0, 1.0, f32(count) + 1.0 - far);
        let f = feathers(p / reach, id, pixel / reach);
        light += f.color * f.solid * shown * left;
        left *= 1.0 - f.solid * shown;
    }
    return light + under(p) * left;
}
