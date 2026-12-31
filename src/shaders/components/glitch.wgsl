// Glitch (operator): tears the picture into shifted strips and blocks.

struct Params {
    tear: f32,   // slider: Tear, 0 to 1, step 0.05, default 0.05, follows beat +0.6
    chance: f32, // slider: How many, 0 to 1, step 0.05, default 0.35
    strips: f32, // slider: Strips, 2 to 60, step 1, default 18
    blocks: f32, // slider: Blocks, 0 to 1, step 0.05, default 0.3
    split: f32,  // slider: Colour split, 0 to 1, step 0.05, default 0.3
    rate: f32,   // slider: Changes, 1 to 20, step 1, default 8
};

fn part(p: vec2f) -> vec3f {
    let tick = floor(u.time * params.rate) % 1000.0;
    // Strips are of uneven height, as two sets of cuts overlap.
    let strip = floor((p.y + 1.0) * params.strips * 0.5) + floor((p.y + 1.0) * params.strips * 0.19) * 7.0;
    let torn = step(hash(vec2f(strip, tick)), params.chance);
    let far = (hash(vec2f(tick, strip + 50.0)) - 0.5) * 2.0 * params.tear * torn;

    let block = floor((p + 4.0) * vec2f(2.5, 5.0));
    let moved = step(hash(block + tick * 3.0), params.chance * params.blocks);
    let jump = (vec2f(hash(block + tick), hash(block + tick + 70.0)) - 0.5) * moved * params.tear * 2.0;

    let q = p + vec2f(far, 0.0) + jump;
    let apart = vec2f(params.split * 0.08 * (0.25 + torn + moved), 0.0);
    return vec3f(under(q + apart).r, under(q).g, under(q - apart).b);
}
