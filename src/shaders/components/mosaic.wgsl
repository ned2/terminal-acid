// Mosaic (operator): the picture in thousands of small tiles that tilt and glint. A
// drop shatters it, and every tile finds its way back.

struct Params {
    size: f32,  // slider: Tile size, 1 to 4, step 0.1, default 1
    gap: f32,   // slider: Gap, 0 to 0.6, step 0.05, default 0.15
    rows: f32,  // slider: Curved rows, 0 to 1, step 1, default 1
    tilt: f32,  // slider: Tilt, 0 to 1, step 0.05, default 0.5
    glint: f32, // slider: Glint, 0 to 2, step 0.1, default 1, follows treble +0.2
    pitch: f32, // slider: Pitch glint, 0 to 2, step 0.1, default 1
    speed: f32, // slider: Lamp, -2 to 2, step 0.1, default 0.3
    lift: f32,  // slider: Lift, 0 to 2, step 0.1, default 1
    burst: f32, // slider: Shatter, 0 to 1, step 0.05, default 1
    gold: f32,  // slider: Gold, 0 to 1, step 0.05, default 0.3
    light: f32, // slider: Brightness, 0 to 3, step 0.1, default 1.5
    keep: f32,  // slider: Keep picture, 0 to 1, step 0.05, default 0.1
};

const RINGS: f32 = 57.0;
const POINTS: i32 = 9919; // as many as there are in so many rings, and the middle one

// The kicks of the last moments on their way out, as heard at a distance.
fn kick(r: f32) -> f32 {
    let loud = echo(0.05, r / 2.0);
    return params.lift * loud * loud;
}

fn point(i: i32) -> Point {
    var it: Point;
    // From one tile to the next: enough for the corners, and for a few pixels each.
    let s = max(max(0.036 * params.size, length(aspect()) / RINGS), 10.0 / u.resolution.y);
    var home: vec2f;
    var front = vec2f(1.0, 0.0);
    var id: vec2i;
    if params.rows > 0.5 && i == POINTS - 1 {
        home = vec2f(0.0);
    } else if params.rows > 0.5 {
        // Every ring has 6 more than the last, so ring n starts after 3 n (n - 1).
        let n = i32(floor(0.5 + sqrt(0.25 + f32(i) / 3.0)));
        let k = i - 3 * n * (n - 1);
        let a = (f32(k) + 0.5 * f32(n % 2)) / f32(6 * n) * 2.0 * PI;
        home = vec2f(cos(a), sin(a)) * f32(n) * s;
        front = vec2f(-sin(a), cos(a)) * PI / 3.0;
        id = vec2i(n, k);
    } else {
        let side = i32(ceil(aspect().x / s));
        let wide = side * 2 + 1;
        id = vec2i(i % wide, i / wide);
        home = vec2f(f32(id.x - side), f32(id.y) - floor(1.0 / s)) * s;
    }
    if any(abs(home) > aspect() + s) {
        return it;
    }
    let own = vec3f(scatter(vec3i(id, 1)), scatter(vec3i(id, 2)), scatter(vec3i(id, 3))) * 2.0 - 1.0;

    // The colour behind it, more by what is brightest, or thin lines would be lost.
    var c = vec3f(0.0);
    var top = vec3f(0.0);
    for (var k = 0; k < 9; k++) {
        let seen = under(home + vec2f(f32(k % 3 - 1), f32(k / 3 - 1)) * s * 0.33);
        c += seen / 9.0;
        top = max(top, seen);
    }
    c = mix(c, top, 0.4) * params.light;
    // A whole tile of something bright is much more light than a thin line of it.
    c /= 1.0 + 0.5 * max(c.r, max(c.g, c.b));

    let r = length(home);
    let out = home / max(r, 0.05);
    let up = kick(r);
    // A drop blows them off. Some are back sooner than others.
    let since = since_drop();
    let gone = params.burst * smoothstep(0.0, 0.25, since) * (1.0 - smoothstep(0.5 + 0.3 * own.x, 1.9 + 0.6 * own.x, since));
    let at = home * (1.0 + 0.05 * up) + (out * (0.25 + 0.5 * own.y * own.y) + own.xz * 0.3) * gone * 0.9;

    let lean = params.tilt * (0.5 * own.xy + 0.25 * vec2f(sin(u.time * 0.9 + own.z * 9.0), cos(u.time * 0.8 + own.x * 9.0)))
        + out * (kick(max(r - 0.06, 0.0)) - kick(r + 0.06)) * 1.5;
    let lamp = vec3f(cos(me.phase) * 1.3, sin(me.phase) * 0.8, 0.8);
    let halfway = normalize(normalize(lamp - vec3f(home, 0.0)) + vec3f(0.0, 0.0, 1.0));
    let shine = pow(max(dot(normalize(vec3f(lean, 1.0)), halfway), 0.0), 40.0);
    // Each listens to a pitch of its own.
    let loud = spectrum(0.5 + 0.45 * own.z, 0);

    let gold = vec3f(1.0, 0.68, 0.25) * params.gold;
    it.light = c * (0.85 + 0.3 * own.x) * (1.0 + 0.8 * up) + gold * 0.03
        + (gold * 0.4 + c * 1.2) * shine * params.glint * (0.35 + params.pitch * loud);
    it.cover = 1.0;
    let half = 0.5 * s * (1.0 - params.gap) * (1.0 + 0.3 * up);
    it.at = at;
    it.along = rotate(front, own.y * (0.12 + 5.0 * gone)) * half * (1.0 - 0.4 * min(abs(lean.x), 1.0));
    it.across = half * (1.0 - 0.4 * min(abs(lean.y), 1.0));
    return it;
}

fn shape(q: vec2f) -> f32 {
    let edge = max(abs(q.x), abs(q.y));
    return smoothstep(1.0, 0.8, edge) * (0.88 + 0.12 * q.y);
}

// What shows through the gaps.
fn part(p: vec2f) -> vec3f {
    return under(p) * params.keep;
}
