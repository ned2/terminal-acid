// Omen (source): ink on a folded page, always about to look like something. It soaks
// outwards with the sound, and a drop folds the page and opens it on another.

struct Params {
    size: f32,    // slider: Size, 0.4 to 2, step 0.05, default 1.2
    speed: f32,   // slider: Change, -1 to 1, step 0.05, default 0.25
    hold: f32,    // slider: Hold, 0 to 0.9, step 0.05, default 0.5
    likeness: f32, // slider: Likeness, 0 to 1, step 0.05, default 0.8
    edge: f32,    // slider: Ragged edge, 0 to 1, step 0.05, default 0.35, follows treble +0.1
    uneven: f32,  // slider: Unevenness, 0 to 0.2, step 0.01, default 0.04
    press: f32,   // slider: Press, 0 to 2, step 0.1, default 0.9
    pitch: f32,   // slider: Pitch reach, 0 to 3, step 0.1, default 1
    drops: f32,   // slider: Fresh ink, 0 to 2, step 0.1, default 1
    fold: f32,    // slider: Fold, 0 to 1, step 0.05, default 0
    grain: f32,   // slider: Texture, 0 to 1, step 0.05, default 0.4
    rim: f32,     // slider: Dried rim, 0 to 2, step 0.1, default 0.8
    stain: f32,   // slider: Window/stain, -1 to 1, step 0.05, default 0.6
    paper: f32,   // slider: Paper, 0 to 0.6, step 0.05, default 0
    glow: f32,    // slider: Glow, 0 to 2, step 0.1, default 1.1
    tint: f32,    // slider: Tint, 0 to 1, step 0.05, default 0.6
    accent: f32,  // slider: Second ink, 0 to 1, step 0.05, default 0.7
    hue: f32,     // slider: Colour, 0 to 1, step 0.01, default 0.55
};
// A few blobs of ink make loose shapes: wings, a mask, two that face each other, a
// pelvis, an insect, lungs. Noise alone never looks like anything. They move from one
// shape to another one blob at a time, so it is mostly between two.

const BLOBS: i32 = 6;
const SHAPES: i32 = 6;

// Each is half of the shape: the middle, upper limb, lower limb, head, island and gap.
// The place, and how wide and high it is. The next table has how it leans.
const PLACES = array<vec4f, 36>(
    vec4f(0.0, 0.0, 0.1, 0.42), vec4f(0.44, 0.24, 0.42, 0.18), vec4f(0.32, -0.22, 0.28, 0.16),
    vec4f(0.05, 0.5, 0.08, 0.1), vec4f(0.64, -0.46, 0.07, 0.1), vec4f(0.24, 0.05, 0.07, 0.12),
    vec4f(0.12, 0.05, 0.32, 0.44), vec4f(0.36, 0.5, 0.1, 0.24), vec4f(0.15, -0.46, 0.17, 0.14),
    vec4f(0.0, 0.3, 0.22, 0.12), vec4f(0.64, 0.08, 0.06, 0.14), vec4f(0.2, 0.12, 0.12, 0.065),
    vec4f(0.0, -0.46, 0.22, 0.08), vec4f(0.36, 0.48, 0.13, 0.14), vec4f(0.42, -0.02, 0.17, 0.38),
    vec4f(0.16, 0.14, 0.2, 0.05), vec4f(0.0, 0.58, 0.06, 0.12), vec4f(0.14, -0.2, 0.06, 0.12),
    vec4f(0.0, 0.14, 0.08, 0.42), vec4f(0.4, 0.16, 0.26, 0.32), vec4f(0.22, -0.36, 0.12, 0.22),
    vec4f(0.0, -0.16, 0.14, 0.1), vec4f(0.0, -0.66, 0.06, 0.08), vec4f(0.19, -0.1, 0.09, 0.12),
    vec4f(0.0, -0.05, 0.13, 0.48), vec4f(0.36, 0.24, 0.34, 0.055), vec4f(0.36, -0.24, 0.34, 0.06),
    vec4f(0.07, 0.48, 0.11, 0.1), vec4f(0.2, 0.72, 0.035, 0.15), vec4f(0.04, 0.02, 0.03, 0.12),
    vec4f(0.0, 0.3, 0.05, 0.38), vec4f(0.28, 0.06, 0.2, 0.4), vec4f(0.46, -0.44, 0.16, 0.09),
    vec4f(0.06, 0.64, 0.14, 0.05), vec4f(0.62, 0.42, 0.06, 0.06), vec4f(0.26, 0.1, 0.05, 0.16));
const LEANS = array<f32, 36>(
    0.0, 0.45, -0.6, 0.0, 0.4, 0.3,
    0.0, -0.4, 0.0, 0.0, 0.1, 0.35,
    0.0, 0.2, -0.12, 0.25, 0.0, 0.2,
    0.0, 0.5, 0.4, 0.0, 0.0, -0.3,
    0.0, 0.7, -0.6, 0.0, -0.5, 0.0,
    0.0, 0.15, -0.6, 0.2, 0.0, 0.15);

// Hills and valleys from about -1 to 1. Time turns the slopes where they are, so that
// nothing seems to boil.
fn slopes(p: vec2f, salt: i32, turn: f32) -> f32 {
    let cell = floor(p);
    let at = p - cell;
    let t = at * at * at * (at * (at * 6.0 - 15.0) + 10.0);
    var v: array<f32, 4>;
    for (var i = 0; i < 4; i++) {
        let corner = vec2f(f32(i & 1), f32(i >> 1u));
        let h = scatter(vec3i(vec2i(cell + corner), salt));
        let a = 2.0 * PI * h + turn * (0.6 + 0.8 * fract(h * 57.0)) * select(-1.0, 1.0, fract(h * 91.0) > 0.5);
        v[i] = dot(at - corner, vec2f(cos(a), sin(a)));
    }
    return 1.5 * mix(mix(v[0], v[1], t.x), mix(v[2], v[3], t.x), t.y);
}

fn blob(q: vec2f, place: vec4f, lean: f32) -> f32 {
    let r = rotate(q - place.xy, -lean);
    let near = length(r / place.zw);
    return near * (near - 1.0) / max(length(r / (place.zw * place.zw)), 0.001);
}

fn joined(a: f32, b: f32, soft: f32) -> f32 {
    let h = max(soft - abs(a - b), 0.0) / soft;
    return min(a, b) - h * h * soft * 0.25;
}

// Where a blob is in one of its turns: the place, and how it leans.
fn held(i: i32, turn: i32, page: i32) -> array<vec4f, 2> {
    let pick = i32(scatter(vec3i(turn, page, 3)) * f32(SHAPES));
    let h = vec3f(scatter(vec3i(turn, i, 4 + page)), scatter(vec3i(turn, i, 5 + page)), scatter(vec3i(turn, i, 6 + page)));
    let known = PLACES[pick * BLOBS + i];
    let anywhere = vec4f(0.7 * h.x, 1.2 * h.y - 0.6, known.zw);
    var place = mix(anywhere, known, params.likeness);
    place = vec4f(place.xy * (0.88 + 0.24 * h.xy), place.zw * (0.9 + 0.35 * h.yz));
    return array(place, vec4f(LEANS[pick * BLOBS + i] + 0.5 * (h.z - 0.5)));
}

fn part(p: vec2f) -> vec3f {
    // After a drop the page shuts at once, and opens slowly on something new.
    let since = since_drop();
    let shutting = smoothstep(0.0, 0.16, since) * (1.0 - smoothstep(0.24, 1.5, since));
    let fold = clamp(max(params.fold, shutting), 0.0, 1.0);
    let page = i32(u.drops) - select(0, 1, since < 0.18);
    let flat_part = max(cos(fold * 0.5 * PI), 0.02);

    var q = vec2f(p.x / flat_part, -p.y) / params.size;
    let signed_q = q;
    let pixel = 2.0 / (u.resolution.y * params.size * flat_part);
    // Both halves are nearly the same. The fold itself is soft.
    q.x = sqrt(q.x * q.x + 0.0004);
    q += params.uneven * vec2f(slopes(signed_q * 1.3 + 7.0, 1, 0.0), slopes(signed_q * 1.5 + 3.0, 2, 0.0));
    let t = me.phase;
    q += 0.13 * vec2f(slopes(q * 1.6 + 5.0, 3, t * 0.7), slopes(q * 1.6 + 11.0, 4, t * 0.7));
    let far = length(q * vec2f(0.95, 1.0));
    if far > 1.35 && params.paper <= 0.0 && params.stain >= 0.0 {
        return under(p);
    }

    var ink = 10.0;
    var second = 10.0;
    var gap = 10.0;
    for (var i = 0; i < BLOBS; i++) {
        let c = t * 0.5 + f32(i) / f32(BLOBS) + 50.0;
        let turn = i32(floor(c));
        let a = held(i, turn, page);
        let b = held(i, turn + 1, page);
        let way = smoothstep(params.hold, 1.0, fract(c));
        let d = blob(q, mix(a[0], b[0], way), mix(a[1].x, b[1].x, way));
        if i < 4 {
            ink = joined(ink, d, 0.14);
        } else if i == 4 {
            second = d;
        } else {
            gap = d;
        }
    }
    ink = -joined(-ink, gap, 0.06);

    // Every beat lets a drop fall, and the last few spread.
    let ease = smoothstep(0.0, 0.3, since_beat());
    for (var k = 0; k < 6 && params.drops > 0.0; k++) {
        const WIDE = array<f32, 7>(0.0, 0.7, 0.95, 1.0, 0.8, 0.45, 0.0);
        let id = vec3i(i32(u.beats) - k, 8, 0);
        let wide = mix(WIDE[k], WIDE[k + 1], ease) * (0.05 + 0.07 * scatter(id)) * params.drops;
        let at = vec2f(0.08 + 0.62 * scatter(id + vec3i(0, 1, 0)), 1.2 * scatter(id + vec3i(0, 2, 0)) - 0.6);
        let d = length(q - at) - wide + 0.02;
        if scatter(id + vec3i(0, 3, 0)) < 0.4 {
            second = joined(second, d, 0.05);
        } else {
            ink = joined(ink, d, 0.08);
        }
    }

    // The edge runs into the paper. Small parts change slower than large ones, as in
    // something thick.
    var rough = 0.0;
    var size = 0.5;
    var scale = 2.6;
    var r = q;
    for (var i = 0; i < 5; i++) {
        let seen = smoothstep(0.5, 0.25, scale * pixel);
        rough += size * seen * slopes(r * scale + 17.0 * f32(i), 10 + i, t * 1.2 / (1.0 + f32(i)));
        r = rotate(r, 0.7);
        size *= 0.6;
        scale *= 2.03;
    }
    // Low sounds are at the bottom, and what was heard before is further out.
    let heard = spectrum(clamp(0.5 + 0.55 * q.y, 0.0, 1.0), i32(q.x * 16.0));
    let pressed = 0.022 * params.press * min(u.bass, 2.5) * exp(-q.x * q.x * 7.0)
        + 0.07 * params.pitch * heard * heard;
    let change = params.edge * 0.34 * rough - pressed;
    ink += change;
    second += change * 0.8;
    let f = min(ink, second);

    // How thick the ink is: washed out in parts, dark where it dried.
    let soft = pixel * 1.3 + 0.002;
    let cover = smoothstep(soft, -soft, f);
    let wash = clamp(0.5 + 0.8 * slopes(q * 1.9 + 31.0, 20, t * 0.3) + 0.5 * rough, 0.0, 1.0);
    let deep = smoothstep(0.0, 0.22, -f);
    let fine = smoothstep(0.03, 0.008, pixel);
    let fibre = noise(vec3f(signed_q * vec2f(22.0, 30.0), 1.0)) - 0.5;
    let speck = noise(vec3f(signed_q * 130.0, 9.0)) - 0.5;
    let grain = params.grain * fine * (fibre + speck);
    var thick = mix(0.3, 0.75, deep) * mix(0.25, 1.5, wash) * (1.0 + 0.7 * grain);
    thick += params.rim * 0.75 * exp(-pow(f / (0.012 + pixel), 2.0));
    thick *= cover;
    // A little of it creeps out further.
    thick += 0.1 * params.grain * exp(-max(f, 0.0) * 22.0) * (1.0 - cover) * (0.6 + 2.0 * fibre * fine);
    thick = max(thick, 0.0);

    let other = smoothstep(-0.02, 0.02, ink - second) * params.accent;
    let plain = mix(vec3f(0.95, 0.92, 0.86), palette(params.hue), params.tint);
    let color = mix(plain, palette(params.hue + 0.45) * 1.15, other);
    // On paper, ink takes light away, but less of its own colour.
    let through = exp(-thick * 4.5 * mix(vec3f(1.0), 1.0 - 0.8 * color, 0.25 + 0.6 * other));
    let rest = select(mix(vec3f(1.0), vec3f(cover), -params.stain), mix(vec3f(1.0), through, params.stain), params.stain >= 0.0);

    let border = vec2f(1.05, 0.8) - abs(signed_q) + 0.006 * rough;
    let sheet = smoothstep(0.0, soft * 2.0, min(border.x, border.y));
    let lit = params.paper * sheet * (1.0 + 0.5 * grain) * (1.0 - 0.6 * fold) * vec3f(1.0, 0.95, 0.85);
    return (under(p) * (1.0 - 0.7 * sheet * min(params.paper * 4.0, 1.0)) + lit) * rest
        + color * thick * params.glow * (1.0 - 0.5 * fold);
}
