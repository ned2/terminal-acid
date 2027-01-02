// Murmuration (source): thousands of birds that fly as one. Waves run through them on
// the beat, and a drop scatters them.

struct Params {
    birds: f32,   // slider: Birds, 1000 to 24000, step 1000, default 14000
    bird: f32,    // slider: Bird size, 0.3 to 4, step 0.1, default 1
    size: f32,    // slider: Flock size, 0.3 to 2, step 0.05, default 0.9
    speed: f32,   // slider: Fly, 0 to 3, step 0.1, default 0.6, follows bass +0.1
    folding: f32, // slider: Folding, 0 to 2, step 0.1, default 1
    ripple: f32,  // slider: Ripple, 0 to 2, step 0.1, default 1
    scatter: f32, // slider: Scatter, 0 to 2, step 0.1, default 1
    pitch: f32,   // slider: Pitch glow, 0 to 2, step 0.1, default 0.7
    streak: f32,  // slider: Streaks, 0 to 5, step 0.1, default 0
    light: f32,   // slider: Brightness, 0 to 2, step 0.1, default 1.3
    dark: f32,    // slider: Silhouette, 0 to 1, step 0.05, default 0
    dusk: f32,    // slider: Dusk, 0 to 1, step 0.05, default 0.2
    hue: f32,     // slider: Colour, 0 to 1, step 0.01, default 0.52
    range: f32,   // slider: Colour range, 0 to 1, step 0.05, default 0.3
};
// Real flocks are thin, and denser at the edge. The dark bands in them are where the
// flock folds over, and where the birds roll to one side and show more wing.

const POINTS: i32 = 24000;

// Where somewhere in the flock is. `b.x` goes along it from -1 to 1, `b.y` across it,
// and `b.z` through it.
fn bend(b: vec3f) -> vec3f {
    let t = me.phase;
    let fold = params.folding;
    // Narrow in places, and wide in others.
    let wide = 1.0 + 0.5 * fold * sin(b.x * 2.1 + t * 0.31) * cos(b.x * 1.3 - t * 0.23);
    // It twists along its length.
    let turned = rotate(vec2f(b.y * 0.72 * wide, b.z * 0.2), fold * (1.1 * sin(b.x * 1.4 - t * 0.37) + 0.5 * sin(t * 0.19)));
    var p = vec3f(b.x * 1.35, turned);
    p.y += fold * (0.26 * sin(b.x * 2.3 + t * 0.47) + 0.1 * sin(b.y * 3.1 + b.x * 1.7 - t * 0.71));
    p.z += fold * (0.4 * sin(b.x * 1.9 - t * 0.41 + 1.0) + 0.2 * sin(b.y * 2.6 + t * 0.53));
    p.x += fold * 0.22 * sin(b.y * 2.4 + b.x * 2.9 + t * 0.59);
    return p;
}

// Seen from below and to the side, which slowly changes.
fn seen(p: vec3f) -> vec3f {
    let t = me.phase;
    let a = rotate(p.xz, 0.9 * sin(t * 0.13));
    let b = rotate(vec2f(p.y, a.y), 0.75 + 0.35 * sin(t * 0.17 + 2.0));
    let leaning = rotate(vec2f(a.x, b.x), 0.3 * sin(t * 0.11 + 1.0));
    let near = 3.4 / (3.4 + b.y);
    let middle = vec2f(0.28 * sin(t * 0.21), 0.12 * sin(t * 0.29 + 1.0) - 0.08);
    return vec3f(leaning * near * params.size + middle, near);
}

fn point(i: i32) -> Point {
    var it: Point;
    if f32(i) >= params.birds {
        return it;
    }
    let h = vec4f(scatter(vec3i(i, 1, 0)), scatter(vec3i(i, 2, 0)), scatter(vec3i(i, 3, 0)), scatter(vec3i(i, 4, 0)));
    // They come forward through the flock, and start again at the back.
    let way = fract(h.x + me.phase * (0.02 + 0.02 * h.w));
    let along = 2.0 * sin(asin(2.0 * way - 1.0) / 3.0); // evenly through a ball
    let out = sqrt(1.0 - along * along) * pow(h.y, 0.4);
    let around = 2.0 * PI * h.z + 0.4 * sin(me.phase * 0.3 + h.w * 6.0);
    let b = vec3f(along, out * cos(around), out * sin(around));

    var place = bend(b);
    let ahead = bend(b + vec3f(0.03, 0.0, 0.0));
    // A drop throws them apart, and they find each other again.
    let since = since_drop();
    let apart = params.scatter * smoothstep(0.0, 0.5, since) * exp(-since * 0.7) * (1.0 - smoothstep(4.0, 7.0, since));
    let off = vec3f(h.y - 0.5, h.w - 0.5, h.z - 0.5) * 1.9 + place * 0.6;
    place += off * apart;
    let at = seen(place);
    let front = seen(ahead + off * apart).xy - at.xy;

    // Every beat, a wave sets off from the front, and they roll as it gets to them.
    let behind = 0.5 - 0.5 * along + 0.06 * b.y;
    let wave = fract(u.clock - behind * 2.0 + 0.5) - 0.5;
    let roll = params.ripple * exp(-wave * wave * 45.0);
    let flap = 0.85 + 0.15 * sin(u.time * (17.0 + 6.0 * h.w) + h.z * 40.0);

    let size = params.bird * 0.0065 * at.z * (0.8 + 0.4 * h.w);
    let heading = normalize(front + vec2f(1e-5, 0.0));
    let sway = rotate(heading, 0.5 * (h.z - 0.5));
    it.at = at.xy;
    it.along = sway * size * (1.0 + params.streak * 2.0);
    it.across = size * (0.55 + 0.75 * roll) * flap * 1.3;

    // Each listens to one pitch, and what is heard goes from the front to the back.
    let heard = spectrum(0.5 + 0.48 * b.y, i32(behind * 24.0));
    let edge = smoothstep(0.0, 0.03, way) * smoothstep(1.0, 0.97, way);
    let tone = palette(params.hue + params.range * (0.5 * along + 0.35 * b.y) - 0.1 * roll);
    let fog = clamp((at.z - 0.6) * 1.3, 0.25, 1.3);
    let bright = params.light * (0.3 + 0.55 * roll + params.pitch * heard * heard) * fog;
    it.light = (tone + 0.15 * roll) * bright * edge * (1.0 - params.dark);
    it.cover = params.dark * edge;
    return it;
}

// Two wings, swept back.
fn shape(q: vec2f) -> f32 {
    let soft = 0.25 + fwidth(q.y);
    let wing = abs(q.x - 0.45 + 0.9 * abs(q.y)) - 0.38 * (1.0 - abs(q.y));
    return smoothstep(soft, 0.0, wing) * smoothstep(1.0, 0.7, abs(q.y));
}

fn part(p: vec2f) -> vec3f {
    // What is left of the day, low in the sky.
    let low = exp(-pow((1.1 - p.y) * 1.3, 2.0));
    let high = exp(-(1.0 - p.y) * 1.1);
    let sky = palette(params.hue - 0.36) * low * 0.4 + palette(params.hue - 0.2) * high * 0.4;
    return under(p) + sky * params.dusk;
}
