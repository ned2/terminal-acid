// Hologram (operator): the picture on a stack of clear panes that sways, each one a
// little further back in time. A drop pulls them apart.

struct Params {
    depth: f32,   // slider: Depth, 0 to 2, step 0.05, default 0.8
    panes: f32,   // slider: Panes, 3 to 16, step 1, default 9
    apart: f32,   // slider: Seconds, 0 to 2, step 0.1, default 1
    speed: f32,   // slider: Sway, -2 to 2, step 0.1, default 0.5
    angle: f32,   // slider: Angle, 0 to 1, step 0.05, default 0.6
    burst: f32,   // slider: Burst, 0 to 1, step 0.05, default 0, follows drop +1
    kick: f32,    // slider: Kick light, 0 to 3, step 0.1, default 1
    light: f32,   // slider: Brightness, 0 to 2, step 0.1, default 1
    rainbow: f32, // slider: Rainbow, 0 to 1, step 0.05, default 0.35
    lines: f32,   // slider: Scan lines, 0 to 1, step 0.05, default 0.25
    edge: f32,    // slider: Glass edges, 0 to 1, step 0.05, default 0.3
};

const EYE: f32 = 2.6; // from the middle of the stack

fn part(p: vec2f) -> vec3f {
    let yaw = params.angle * 0.75 * sin(me.phase * 1.1);
    let nod = params.angle * 0.35 * sin(me.phase * 0.73 + 1.0);
    // Turning the eye around the stack looks the same as turning the stack.
    let a = rotate(vec2f(0.0, -EYE), nod);
    let b = rotate(vec2f(p.y, EYE), nod);
    let eye = vec3f(rotate(vec2f(0.0, a.y), yaw), a.x).xzy;
    let ray = vec3f(rotate(vec2f(p.x, b.y), yaw), b.x).xzy;

    let deep = params.depth * (1.0 + 2.0 * params.burst);
    let n = i32(params.panes);
    var front = vec3f(0.0);
    var light = vec3f(0.0); // of all the others
    for (var i = 0; i < n; i++) {
        let s = f32(i) / f32(n - 1); // 0 is at the back, and 1 is now
        let t = ((0.5 - s) * deep - eye.z) / ray.z;
        let q = eye.xy + ray.xy * t;
        let beyond = max(abs(q.x) - aspect().x, abs(q.y) - 1.0);
        if beyond > 0.02 {
            continue;
        }
        let c = earlier(q, (1.0 - s) * params.apart);
        // Channels that change places look like another colour, for next to nothing.
        let tone = mix(c, c.gbr, params.rainbow * (1.0 - s) * (0.5 + 0.5 * sin(nod * 4.0 + p.y)));
        // Kicks go through the stack from the back. The front must not flash.
        let loud = echo(0.05, s * 0.7);
        let lit = 1.0 + params.kick * loud * loud * (1.0 - 0.75 * s);
        let share = select(0.25 + 0.75 * s * s, 4.0, i == n - 1) * 2.2 / f32(n);
        let seen = tone * share * lit * smoothstep(0.02, -0.02, beyond);
        if i == n - 1 {
            front = seen;
        } else {
            light += seen;
        }
        light += vec3f(0.03, 0.055, 0.085) * params.edge * max(1.0 - abs(beyond) * 50.0, 0.0);
    }
    // Together they may be a lot, so what is bright already gets less of them.
    light = front + light / (1.0 + bright(light) + bright(front));
    let row = p.y * 17.5 - u.time * 0.48;
    // In a small picture, there is no room for these.
    let lines = params.lines * smoothstep(300.0, 700.0, u.resolution.y);
    return light * params.light * (1.0 - lines * (0.5 + 0.5 * cos(row * 2.0 * PI)));
}
