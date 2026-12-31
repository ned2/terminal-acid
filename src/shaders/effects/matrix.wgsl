// Matrix: digital rain that drifts slowly down. Each beat swells the leading
// glyphs, lights up a new set of columns, and sends a ripple through the code;
// "Beat drop" makes it throw the rain down several rows too. Each column also
// glows with one pitch, low in the middle and high at the sides.

struct Params {
    speed: f32,   // slider: Fall speed, 0 to 5, step 0.1, default 1
    surge: f32,   // slider: Beat drop, 0 to 2, step 0.05, default 0
    drift: f32,   // slider: Drift, 0 to 2, step 0.05, default 0.2
    pulse: f32,   // slider: Text pulse, 0 to 3, step 0.1, default 1
    strike: f32,  // slider: Beat flash, 0 to 3, step 0.1, default 1
    size: f32,    // slider: Glyph size, 0.03 to 0.25, step 0.01, default 0.08
    tail: f32,    // slider: Tail length, 1 to 30, step 1, default 9
    density: f32, // slider: Density, 0.2 to 3, step 0.1, default 1
    react: f32,   // slider: Music glow, 0 to 3, step 0.1, default 1
    ripple: f32,  // slider: Beat ripple, 0 to 4, step 0.1, default 1
    change: f32,  // slider: Glyph changes, 0 to 10, step 0.5, default 2
    depth: f32,   // slider: Far rain, 0 to 1, step 0.05, default 0.45
    glow: f32,    // slider: Afterglow, 0.02 to 1, step 0.02, default 0.06
    hue: f32,     // slider: Colour, 0 to 1, step 0.01, default 0.65
};

// Katakana and digits, 5 by 7 dots: rows 0 to 3, then rows 4 to 6.
const GLYPHS: i32 = 36;
const FONT = array<vec2u, GLYPHS>(
    vec2u(0x6521fu, 0x0884u), vec2u(0x31110u, 0x1085u), vec2u(0x8c7e4u, 0x1110u), vec2u(0x213e0u, 0x7c84u), // ア イ ウ エ
    vec2u(0x623e8u, 0x212au), vec2u(0x94be2u, 0x2652u), vec2u(0xf93e4u, 0x1084u), vec2u(0x8cbc0u, 0x1910u), // オ カ キ ク
    vec2u(0x427c2u, 0x1108u), vec2u(0x843e0u, 0x7e10u), vec2u(0x52beau, 0x0888u), vec2u(0x9c060u, 0x1d10u), // ケ コ サ シ
    vec2u(0x443e0u, 0x4544u), vec2u(0x54be2u, 0x7042u), vec2u(0xacbc0u, 0x1918u), vec2u(0xad6a0u, 0x1110u), // ス セ タ ツ
    vec2u(0x27c0eu, 0x0884u), vec2u(0x27c84u, 0x0444u), vec2u(0x223e4u, 0x12aeu), vec2u(0x8a080u, 0x4631u), // テ ナ ネ ハ
    vec2u(0x0fc21u, 0x7821u), vec2u(0x213e4u, 0x12b5u), vec2u(0x7000eu, 0x3c00u), vec2u(0x22a10u, 0x042au), // ヒ ホ ミ メ
    vec2u(0xf8be0u, 0x7042u), vec2u(0xfc21fu, 0x7e10u), vec2u(0x87c0eu, 0x1110u), vec2u(0x294a4u, 0x36b5u), // モ ヨ ラ ル
    vec2u(0x8463fu, 0x1110u), vec2u(0xae62eu, 0x3a33u), vec2u(0x210c4u, 0x3884u), vec2u(0x4422eu, 0x7c44u), // ワ 0 1 2
    vec2u(0x4111fu, 0x3a30u), vec2u(0x4a988u, 0x211fu), vec2u(0x2221fu, 0x0842u), vec2u(0x7462eu, 0x3a31u), // 3 4 7 8
);

fn dot_at(glyph: i32, at: vec2i) -> f32 {
    if any(at < vec2i(0)) || at.x > 4 || at.y > 6 {
        return 0.0;
    }
    var font = FONT; // WGSL can only look up a changing index in a variable
    let half = font[glyph];
    let bits = select(half.x >> u32(at.y * 5 + at.x), half.y >> u32(max(at.y - 4, 0) * 5 + at.x), at.y > 3);
    return f32(bits & 1u);
}

// How lit a point of a cell is, 0 to 1. Blending the dots rounds off corners.
// `scale` may reach about 1.15 before the glyph outgrows its cell.
fn glyph_shape(glyph: i32, inside: vec2f, scale: f32, cell_pixels: f32) -> f32 {
    // Mirrored, as in the film, with a gap around each glyph.
    let from_middle = (vec2f(1.0 - inside.x, inside.y) - 0.5) / scale;
    let at = from_middle * vec2f(6.4, 8.6) + vec2f(2.0, 3.0);
    let i = vec2i(floor(at));
    let f = fract(at);
    let top = mix(dot_at(glyph, i), dot_at(glyph, i + vec2i(1, 0)), f.x);
    let bottom = mix(dot_at(glyph, i + vec2i(0, 1)), dot_at(glyph, i + vec2i(1, 1)), f.x);
    let sharp = smoothstep(0.3, 0.6, mix(top, bottom, f.y));
    // Too small to read, as in tmux: a plain block looks better than noise.
    return mix(0.75, sharp, smoothstep(5.0, 10.0, cell_pixels));
}

// One sheet of rain. x is the green light, y the white of the leading glyphs.
// `pulse` is how strongly the brightest glyphs swell on a beat.
fn rain(p: vec2f, size: f32, seed: f32, pulse: f32) -> vec2f {
    let cell = vec2f(size * 0.76, size);
    let grid = p / cell + vec2f(500.5, 500.0); // keeps cell numbers positive
    let id = floor(grid);
    let inside = fract(grid);
    let column = hash(vec2f(id.x, seed));

    // Mirrored about the middle, so bass falls in the centre.
    let across = abs((id.x + 0.5 - 500.5) * cell.x) / aspect().x;
    let level = spectrum(across * 0.85, 0);

    // Drops follow each other down the column in whole steps.
    let gap = (params.tail * 1.6 + 12.0) * (0.7 + 0.8 * column) / params.density;
    let head = floor(u.travel * (7.0 + 9.0 * hash(vec2f(seed, id.x))) + column * 400.0);
    let behind = (head - id.y) - gap * floor((head - id.y) / gap); // steps above the head
    let tail = params.tail * (0.5 + 0.5 * column + 0.8 * params.react * level);
    var light = exp(-behind / max(tail * 0.5, 0.1)) * smoothstep(gap, gap - 3.0, behind);
    light *= 0.4 + params.react * (1.5 * level + 0.15 * u.bass);

    // The leading glyphs and the brightest columns swell and flare on a beat,
    // then shrink and dim until the next one.
    let prominent = pulse * max(exp(-behind / 4.0), smoothstep(0.6, 1.4, light));
    let scale = 1.0 + min(prominent, 1.0) * mix(-0.32, 0.15, u.beat);
    let throb = mix(1.0 / (1.0 + 1.2 * prominent), 1.0 + 1.2 * prominent, u.beat);
    light *= throb;

    // Each beat strikes its own set of columns: they flare and scramble.
    let struck = step(hash(vec2f(id.x + 31.0 * seed, u.beats % 997.0)), 0.4);
    let flash = struck * u.beat * params.strike;
    light *= 1.0 + 2.0 * flash;

    // Other glyphs change now and then, each at its own moment.
    let own = hash(id + seed * 17.0);
    let tick = floor(u.time * params.change * (0.15 + own * own * 2.0) + own * 50.0) + struck * (u.beats % 997.0);
    let glyph = min(i32(hash(id + vec2f(tick * 7.0, seed * 31.0)) * f32(GLYPHS)), GLYPHS - 1);
    let shape = glyph_shape(glyph, inside, scale, size * 0.5 * u.resolution.y);

    let first = step(behind, 0.99) + min(flash, 1.5) * 0.7 * exp(-behind / 3.0);
    let halo = 0.10 * light * (1.0 - length(inside - 0.5));
    return vec2f(light * shape + halo, first * shape * throb * (0.5 + 0.8 * level * params.react));
}

fn draw(uv: vec2f, p: vec2f) -> vec3f {
    // `beat` fades at a known rate, which tells how long ago the beat was.
    let ago = -log(max(u.beat, 0.0001)) / 5.0;
    let r = length(p);
    let d = r - ago * 2.6;
    let wave = exp(-d * d * 30.0) * exp(-ago * 2.2) * params.ripple;
    let q = p - p / max(r, 0.001) * wave * smoothstep(0.0, 0.4, r) * 0.06 * sin(d * 11.0 + 1.6);

    let green = pow(palette(params.hue), vec3f(2.0));
    let pale = mix(green, vec3f(1.0), 0.75);

    let near = rain(q, params.size, 1.0, params.pulse);
    let far = rain(q * 1.05 + vec2f(0.013, 0.0), params.size * 0.55, 2.0, 0.0) * params.depth;
    var color = green * near.x * (1.0 + 1.2 * wave) + pale * near.y * 1.3;
    color += (green * 0.55 * far.x + green * 0.5 * far.y) * (1.0 - min(near.x + near.y, 1.0));
    color += green * wave * 0.05;

    // Old light lingers, like the phosphor of a green screen.
    return max(color, before(p) * green_only(green) * fade(params.glow));
}

// Lingering light loses its white first.
fn green_only(green: vec3f) -> vec3f {
    return mix(vec3f(1.0), min(green + 0.35, vec3f(1.0)), min(u.dt * 25.0, 1.0));
}

fn look(uv: vec2f, p: vec2f) -> vec3f {
    // Fine scan lines, only where there are enough pixels to show them.
    let lines = 0.92 + 0.08 * cos(uv.y * u.resolution.y * PI * 0.5);
    return before(p) * mix(1.0, lines, step(300.0, u.resolution.y));
}
