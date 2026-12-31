// Horizon: the spectrum as a mountain range, receding under a striped sun.

struct Params {
    height: f32,  // slider: Mountains, 0 to 3, step 0.1, default 1
    camera: f32,  // slider: Camera height, 0.4 to 2.5, step 0.1, default 1.1
    valley: f32,  // slider: Valley width, 0 to 0.8, step 0.05, default 0.2
    grid: f32,    // slider: Grid lines, 0 to 40, step 2, default 16
    lines: f32,   // slider: Line glow, 0 to 3, step 0.1, default 1
    sun: f32,     // slider: Sun size, 0 to 0.9, step 0.02, default 0.46
    pulse: f32,   // slider: Sun pulse, 0 to 3, step 0.1, default 1
    glow: f32,    // slider: Afterglow, 0 to 0.95, step 0.05, default 0.4
    hue: f32,     // slider: Colour shift, 0 to 1, step 0.01, default 0
};

const HORIZON: f32 = 0.05;

fn tint(t: f32) -> vec3f {
    return palette(t + params.hue);
}

// Height of the land: low notes at the sides, high notes toward the valley.
fn land(x: f32, row: i32) -> f32 {
    let side = abs(x) / 2.2;
    let rise = smoothstep(params.valley, params.valley + 0.35, side);
    return params.height * 1.1 * rise * spectrum(abs(1.0 - side), row);
}

fn sky(p: vec2f) -> vec3f {
    let up = HORIZON - p.y;
    var color = mix(tint(0.14) * 0.4, vec3f(0.015, 0.0, 0.07), smoothstep(0.0, 0.75, up));

    let cell = floor(p * 45.0);
    let star = step(0.985, hash(cell + 200.0)) * exp(-20.0 * dot(fract(p * 45.0) - 0.5, fract(p * 45.0) - 0.5));
    color += star * (0.3 + 0.7 * u.treble * hash(cell + 77.0));

    let size = params.sun * (1.0 + 0.08 * params.pulse * (u.bass - 1.0));
    let q = p - vec2f(0.0, HORIZON - 0.32);
    let d = length(q) - size;
    let across = q.y / max(size, 0.01); // -1 at the top, 1 at the bottom
    let gap = smoothstep(-0.1, 1.0, across) * 0.75;
    let stripe = smoothstep(gap * 0.88, gap * 1.12 + 0.001, fract(across * 5.0 - u.time * 0.15));
    let face = tint(mix(0.88, 1.12, smoothstep(-0.8, 0.8, across))) * 1.5;
    if params.sun > 0.0 {
        color = mix(color, face, smoothstep(0.006, -0.006, d) * mix(1.0, stripe, step(-0.1, across)));
        color += tint(1.08) * 0.35 * exp(-max(d, 0.0) * 5.0) * (0.5 + 0.5 * params.pulse * u.beat);
    }
    return color;
}

fn draw(uv: vec2f, p: vec2f) -> vec3f {
    let pixel = 2.0 / u.resolution.y;
    var color = sky(p);
    // Walk away from the viewer until the land rises above this pixel.
    var last_y = 10.0;
    var last_z = 0.9;
    for (var i = 0; i < HISTORY; i++) {
        let z = 1.0 + (f32(i) + u.scroll) * 0.16;
        let y = HORIZON + (params.camera - land(p.x * z, i)) / z;
        if p.y > y - pixel {
            let t = clamp((last_y - p.y) / max(last_y - y, 0.0001), 0.0, 1.0);
            let far = mix(last_z, z, t);
            let high = land(p.x * far, i);
            let fog = exp(-(far - 1.0) * 0.28);
            let ink = tint(0.18 + 0.32 * min(high * 1.6, 1.0));

            var line = exp(-abs(p.y - y) / (pixel * 1.3));
            let column = abs(fract(p.x * far * params.grid * 0.25 + 0.5) - 0.5);
            let thin = pixel * far * params.grid * 0.25;
            line = max(line, 0.6 * exp(-column / (thin * 1.3)) * step(1.0, params.grid));
            color = mix(tint(0.16) * 0.2, ink * 0.25 * high + vec3f(0.008, 0.0, 0.025), fog);
            color += ink * line * params.lines * fog * (0.7 + 0.5 * u.bass);
            break;
        }
        last_y = min(last_y, y);
        last_z = z;
    }
    return mix(color, before(p), pow(params.glow, u.dt * 60.0));
}

fn look(uv: vec2f, p: vec2f) -> vec3f {
    return before(p);
}
