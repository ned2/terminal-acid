// Tesseract (source): a cube with a fourth dimension, turning through itself.

struct Params {
    size: f32,   // slider: Size, 0.1 to 2, step 0.05, default 0.75
    speed: f32,  // slider: Turn, -3 to 3, step 0.1, default 0.3, follows bass +0.1
    round: f32,  // slider: Rounded, 0 to 1, step 0.05, default 0.35
    depth: f32,  // slider: Depth, 0 to 1, step 0.05, default 0.6
    width: f32,  // slider: Thickness, 0.005 to 0.1, step 0.005, default 0.02
    faces: f32,  // slider: Faces, 0 to 1, step 0.05, default 0.3
    pitch: f32,  // slider: Pitch glow, 0 to 3, step 0.1, default 1.2
    pulse: f32,  // slider: Beat light, 0 to 3, step 0.1, default 1
    glow: f32,   // slider: Glow, 0 to 2, step 0.1, default 0.6
    x: f32,      // slider: Left/right, -1.5 to 1.5, step 0.05, default 0
    y: f32,      // slider: Up/down, -1 to 1, step 0.05, default 0
    hue: f32,    // slider: Colour, 0 to 1, step 0.01, default 0.12
    range: f32,  // slider: Colour range, 0 to 1, step 0.05, default 0.5
};
// Its corners are at -1 or 1 in each of x, y, z and w. An eye in the fourth dimension
// sees a solid shape, and the eye here sees that. The edges go in four directions,
// and each of those listens to a part of the pitches.
//
// On every face, two of the numbers, k and l, are as far from 0 as they get, and so
// equal or opposite. So 12 of these tests find all 24 faces that a ray goes through.

// From the shape's own directions to those of the eye.
fn turned(v: vec4f) -> vec4f {
    let a = me.phase;
    var q = v;
    let first = rotate(q.zw, a);
    q = vec4f(q.xy, first);
    let second = rotate(vec2f(q.x, q.y), a * 0.5);
    q = vec4f(second, q.zw);
    let third = rotate(q.xz, a * 0.25 + 0.5);
    q = vec4f(third.x, q.y, third.y, q.w);
    let last = rotate(q.yz, 0.45 + 0.25 * sin(a * 0.25));
    return vec4f(q.x, last, q.w);
}

// What the faces are made of: flat ones, or parts of a ball, or in between.
fn along(a: vec4f, b: vec4f, k: i32) -> f32 {
    return (1.0 - params.round) * a[k] * b[k] + 0.25 * params.round * dot(a, b);
}

struct Seen {
    at: vec2f,
    big: f32,
};

// Where a point on an edge is on the screen, and how much the fourth dimension makes
// of it.
fn look(corner: vec4f, k: i32, turn: mat4x4f, high: f32, back: f32) -> Seen {
    let p = turn * corner / sqrt(along(corner, corner, k));
    let big = 1.0 / (high - p.w);
    return Seen(p.xy * big * back / (p.z * big + back), big);
}

fn part(p: vec2f) -> vec3f {
    let q = p - vec2f(params.x, -params.y);
    // How far off the eye in the fourth dimension is. At 2 it would touch.
    let high = mix(6.0, 2.25, sqrt(params.depth));
    let most = 2.0 / sqrt(high * high - 4.0); // nothing is further out than this
    let scale = sqrt(most * 2.0 / high) / params.size;
    let back = most * 2.5;
    let widest = back * most / sqrt(back * back - most * most);
    let margin = 0.25;
    if length(q) > widest / scale + margin {
        return under(p);
    }

    let turn = mat4x4f(
        turned(vec4f(1.0, 0.0, 0.0, 0.0)),
        turned(vec4f(0.0, 1.0, 0.0, 0.0)),
        turned(vec4f(0.0, 0.0, 1.0, 0.0)),
        turned(vec4f(0.0, 0.0, 0.0, 1.0)),
    );
    // All that the ray meets is e + a * o + b * d, where a and b are above 0.
    let ray = vec3f(q * scale, back);
    let e = vec4f(0.0, 0.0, 0.0, high) * turn;
    let o = vec4f(0.0, 0.0, -back, -1.0) * turn;
    let d = vec4f(ray, 0.0) * turn;

    var edges = vec4f(0.0);
    var film = vec3f(0.0);
    for (var which = 0; which < 12; which++) {
        // The two that are equal, and the two that are left.
        let pair = array(vec4i(0, 1, 2, 3), vec4i(0, 2, 1, 3), vec4i(0, 3, 1, 2),
            vec4i(1, 2, 0, 3), vec4i(1, 3, 0, 2), vec4i(2, 3, 0, 1))[which / 2];
        let sign_of = f32(which % 2) * 2.0 - 1.0;
        let k = pair.x;
        let l = pair.y;
        let es = e[k] - sign_of * e[l];
        let os = o[k] - sign_of * o[l];
        let ds = d[k] - sign_of * d[l];
        let n = max(os * os + ds * ds, 0.000001);
        let start = e - es / n * (os * o + ds * d);
        let way = ds * o - os * d;
        let qa = along(way, way, k);
        let qb = along(start, way, k);
        let qc = along(start, start, k) - 1.0;
        let root = qb * qb - qa * qc;
        if root <= 0.0 || qa < 0.000001 {
            continue;
        }
        for (var side = -1.0; side < 2.0; side += 2.0) {
            let r = (-qb + side * sqrt(root)) / qa;
            let a = -es * os / n + r * ds;
            let b = -es * ds / n - r * os;
            if a <= 0.0 || b <= 0.0 {
                continue;
            }
            let hit = start + r * way;
            let reach = abs(hit[k]);
            // A little of what is past the edges, or the outermost would be cut in half.
            let over = max(abs(hit[pair.z]), abs(hit[pair.w])) / reach;
            if over > 1.4 {
                continue;
            }
            let near = clamp(1.25 - 0.5 * b / a, 0.15, 1.2);

            if over < 1.0 && params.faces > 0.0 {
                // A thin film shines most where it is seen from the side.
                let from_eye = o + b / a * d;
                let flat_part = along(hit, from_eye, k);
                let gap = -es / a;
                var normal: vec3f;
                for (var i = 0; i < 3; i++) {
                    let to = vec4f(turn[0][i], turn[1][i], turn[2][i], turn[3][i]);
                    normal[i] = along(hit, to, k) * gap - flat_part * (to[k] - sign_of * to[l]);
                }
                let facing = dot(normal, ray) / max(length(normal) * length(ray), 0.000001);
                let tone = params.hue + params.range * (0.16 * f32(k + l));
                film += palette(tone) * near * 0.09 / sqrt(facing * facing + 0.02);
            }

            // Both of the edges that are near, and the direction that each goes in.
            for (var other = 0; other < 2; other++) {
                let i = select(pair.w, pair.z, other == 0);
                let j = select(pair.z, pair.w, other == 0);
                // Start at the corner's own numbers, and go along the edge to where
                // it comes closest on the screen.
                var corner = sign(hit);
                var place = clamp(hit[j] / reach, -1.0, 1.0);
                var seen: Seen;
                var off: vec2f;
                for (var tries = 0; tries < 3; tries++) {
                    corner[j] = place;
                    seen = look(corner, k, turn, high, back);
                    off = q - seen.at / scale;
                    if tries == 2 {
                        break;
                    }
                    corner[j] = place + 0.02;
                    let way_on = (look(corner, k, turn, high, back).at - seen.at) / scale;
                    let sideways = way_on.x * off.y - way_on.y * off.x;
                    if sideways * sideways > 0.12 * dot(way_on, way_on) {
                        break; // too far off to see
                    }
                    let step_on = 0.02 * dot(off, way_on) / max(dot(way_on, way_on), 0.0000001);
                    place = clamp(place + clamp(step_on, -0.4, 0.4), -1.0, 1.0);
                }
                let away = length(off);
                // What is big because it is near is thick, too.
                let thick = params.width * clamp(0.65 * high * seen.big, 0.4, 2.0);
                let front = (place - since_beat() * 5.0 + 1.6) * 2.5;
                let runs = select(0.0, exp(-front * front), j == i32(u.beats) % 4) * params.pulse;
                let light = near * (stroke(away, thick) * 1.2 + params.glow * 0.3 * exp(-away * 20.0))
                    * (1.0 + 2.0 * runs) * smoothstep(1.4, 1.1, over);
                edges[j] = max(edges[j], light);
            }
        }
    }

    var light = film * params.faces;
    for (var j = 0; j < 4; j++) {
        let loud = spectrum(0.06 + 0.24 * f32(j), 0);
        light += palette(params.hue + params.range * 0.33 * f32(j)) * edges[j] * (0.5 + params.pitch * loud);
    }
    return under(p) + light * smoothstep(widest / scale + margin, widest / scale, length(q));
}
