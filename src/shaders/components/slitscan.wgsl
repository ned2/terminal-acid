// Slit scan (operator): every row of the picture is from a different moment, so what
// moves bends. Kicks run down it, and the gate makes a corridor of the last seconds.

struct Params {
    span: f32,  // slider: Seconds, 0 to 2, step 0.1, default 1.5
    rings: f32, // slider: Rows to rings, 0 to 1, step 0.05, default 0
    turn: f32,  // slider: Direction, -1 to 1, step 0.05, default 0
    slats: f32, // slider: Slats, 0 to 40, step 1, default 0
    kick: f32,  // slider: Kick, 0 to 2, step 0.1, default 0.5, follows bass +0.1
    gate: f32,  // slider: Gate, 0 to 1, step 0.05, default 0
    wide: f32,  // slider: Gate size, 0.1 to 1, step 0.05, default 0.4
    speed: f32, // slider: Slit drift, -1 to 1, step 0.05, default 0.25
};

// Two walls that go far away. Their light comes from one slit in the picture, and the
// further away a place is, the later it left. The slit wanders, as the picture may be
// dark anywhere.
fn corridor(p: vec2f) -> vec3f {
    let d = max(abs(p.x), 0.0001);
    let far = params.wide / d;
    let seconds = params.span * clamp(1.0 - (far - 0.25) / 3.0, 0.0, 1.0);
    let slit = 0.3 + me.phase - params.speed * seconds;
    let x = (abs(fract(slit * 0.5) * 2.0 - 1.0) * 1.8 - 0.9) * aspect().x;
    let wall = vec2f(x, p.y / d * 0.5);
    // Far away, a pixel holds a long stretch of the wall and of time.
    let stretch = far / d * 2.0 / u.resolution.y;
    var c = vec3f(0.0);
    for (var i = -1; i <= 1; i++) {
        let o = f32(i) * stretch;
        c += earlier(wall + vec2f(0.0, o * 0.25), max(seconds + o * 0.3, 0.0));
    }
    let fog = exp(-max(far - 2.0, 0.0) * 0.35) * smoothstep(0.0, 0.02, d);
    return c * 0.43 * fog * smoothstep(1.25, 0.95, abs(wall.y));
}

fn part(p: vec2f) -> vec3f {
    let q = rotate(p, params.turn * PI);
    // From 0, which is now, to 1.
    var t = mix((q.y + 1.0) * 0.5, length(p) / length(aspect()), params.rings);
    t = clamp(t, 0.0, 1.0);
    if params.slats > 0.5 {
        t = floor(t * params.slats) / params.slats;
    }
    // A kick is a ripple in time.
    let loud = 0.25 * (echo(0.05, t * 0.8) * 2.0 + echo(0.05, t * 0.8 + 0.07) + echo(0.05, max(t * 0.8 - 0.07, 0.0)));
    let ripple = params.kick * 0.15 * loud * smoothstep(0.0, 0.15, t);
    if params.gate <= 0.0 {
        return earlier_smooth(p, t * params.span + ripple);
    }
    // The gate opens from the middle.
    let open = smoothstep(0.0, 0.15, params.gate * (aspect().x + 0.2) - abs(q.x));
    if open <= 0.0 {
        return earlier_smooth(p, t * params.span + ripple);
    }
    let inside = corridor(q);
    if open >= 1.0 {
        return inside;
    }
    return mix(earlier_smooth(p, t * params.span + ripple), inside, open);
}
