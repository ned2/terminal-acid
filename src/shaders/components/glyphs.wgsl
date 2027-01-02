// The sets: 0 all of them, 1 runes, 2 alchemy and planets, 3 hieroglyphs,
// 4 cuneiform, 5 geometry and maths, 6 terminal.

// Every glyph changes at least once in this many beats.
const LONGEST: i32 = 12;

// The beat on which glyph `i` last changed, as of `beat`.
fn changed_at(i: i32, beat: i32) -> i32 {
    if params.change <= 0.0 {
        return 0;
    }
    for (var at = beat; at > max(beat - LONGEST, 0); at--) {
        if hash(vec2f(f32(i) * 7.0 + 3.0, f32(at))) < params.change || (at + i * 5) % LONGEST == 0 {
            return at;
        }
    }
    return 0;
}

// The symbol that glyph `i` turned into on a beat.
fn symbol(i: i32, beat: i32) -> i32 {
    let pick = hash(vec2f(f32(beat) + 11.0, f32(i) * 13.0 + 5.0));
    let kind = i32(params.kind + 0.5);
    if kind == 0 {
        return min(i32(pick * f32(SYMBOLS)), SYMBOLS - 1);
    }
    return (kind - 1) * SYMBOLS_IN_SET + min(i32(pick * f32(SYMBOLS_IN_SET)), SYMBOLS_IN_SET - 1);
}

fn part(p: vec2f) -> vec3f {
    let count = i32(params.count + 0.5);
    let pixel = 2.0 / u.resolution.y;
    let beat = i32(u.beats);
    let ago = since_beat();
    let melted = smoothstep(0.0, 0.35, ago);

    var color = under(p);
    // From far to near. The first is the nearest, and in the middle.
    for (var i = count - 1; i >= 0; i--) {
        let n = f32(i);
        let own = hash(vec2f(n * 3.0 + 1.0, 8.0));
        let near = select(0.55 + 0.4 * own, 1.0, i == 0);
        let size = params.size * near * pow(params.count, -0.3);

        // A spiral like the seeds of a sunflower fills the picture evenly.
        let turn = n * 2.39996 + me.phase * 0.35;
        let far = select(sqrt((n + 1.0) / params.count), 0.0, i == 0) * params.spread;
        let wander = vec2f(sin(me.phase * 0.9 + n * 1.7), cos(me.phase * 0.7 + n * 2.9)) * 0.08;
        let middle = vec2f(cos(turn) * aspect().x, sin(turn)) * far * 0.8 + wander;
        let away = (p - middle) / size;
        if dot(away, away) > 2.25 {
            continue;
        }

        let way = select(-1.0, 1.0, own > 0.5);
        let tilt = 0.12 * sin(me.phase * 1.3 + n * 4.0) + way * params.spin * me.phase;
        let at = rotate(away, -tilt);
        let last = changed_at(i, beat);
        var d = glyph(symbol(i, last), at);
        if last == beat && last > 0 && melted < 1.0 {
            let old = glyph(symbol(i, changed_at(i, beat - 1)), at);
            // Halfway, thin lines would cancel out, so swell a little.
            d = mix(old, d, melted) - 0.14 * melted * (1.0 - melted);
        }
        d *= size;

        // Lines thinner than a pixel would break up.
        let body = smoothstep(pixel * 1.2, -pixel * 0.4, d);
        let width = 0.03 * size;
        let line = smoothstep(pixel * 1.2, -pixel * 0.2, abs(d + width) - width);
        let solid = mix(body, max(line, body * 0.06), params.line);

        let level = spectrum(0.05 + 0.75 * fract(own * 7.0), 0);
        let light = near * (0.6 + params.react * level * 1.3);
        let tint = palette(params.hue + 0.5 * (own - 0.5) + 0.06 * at.y);
        let halo = exp(-max(d, 0.0) / size * 9.0) * smoothstep(1.5, 0.9, length(away)) * params.glow * 0.45;
        color = mix(color, tint * light * 1.3, solid) + tint * light * halo * (1.0 - solid);
    }
    return color;
}
