fn part(p: vec2f) -> vec3f {
    let q = p - vec2f(params.x, -params.y);
    let ago = since_beat();
    let strength = exp(-ago / params.linger) * (1.0 - smoothstep(1.3, 1.8, ago));
    let r = length(q);
    let edge = ago * params.pace + params.rough * 0.25 * ring_wave(turn_of(q));
    let d = abs(r - edge);
    // Inside the ring the glow is longer, like a wake.
    let wake = exp(-d * select(20.0, 5.0, r < edge));
    let light = stroke(d, params.width) * 1.4 + params.glow * 0.5 * wake;
    return under(p) + palette(params.hue + r * 0.12) * light * strength;
}
