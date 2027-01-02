// What a component saw underneath in the last two seconds or so, for those that call
// earlier(). `me` tells how to find a moment in it.

@group(0) @binding(9) var past: texture_2d_array<f32>;

// So many kept pictures before the newest, at a place from 0 to 1.
fn kept(uv: vec2f, back: f32) -> vec3f {
    let all = i32(textureNumLayers(past));
    let i = i32(me.newest) - i32(min(back, max(me.kept - 1.0, 0.0)));
    let c = textureSampleLevel(past, smp, uv, (i + all) % all, 0.0).rgb;
    return c / max(1.0 - max(c.r, max(c.g, c.b)), 0.02); // as remember.wgsl put it in
}

// How many kept pictures ago that was. Below 0, it is after the newest.
fn pictures_ago(seconds: f32) -> f32 {
    return (seconds - me.age) * me.rate;
}

// under(p) so many seconds ago. When there is nothing that old yet, it is the oldest.
fn earlier(p: vec2f, seconds: f32) -> vec3f {
    if me.kept < 1.0 {
        return under(p); // there is no memory for it yet
    }
    let uv = p / aspect() * 0.5 + 0.5;
    let f = pictures_ago(seconds);
    if f <= 0.0 {
        return mix(under(p), kept(uv, 0.0), clamp(seconds / max(me.age, 0.0001), 0.0, 1.0));
    }
    return mix(kept(uv, floor(f)), kept(uv, floor(f) + 1.0), fract(f));
}

// The same, for when the time differs from place to place. Something that moves would
// come apart into steps, so this follows it from one picture to the next.
fn earlier_smooth(p: vec2f, seconds: f32) -> vec3f {
    const TRIES: i32 = 4; // each way
    const STEP: f32 = 2.4; // in pixels of a kept picture
    let f = pictures_ago(seconds);
    if f <= 0.0 || me.kept < 1.0 {
        return earlier(p, seconds);
    }
    let uv = p / aspect() * 0.5 + 0.5;
    let a = floor(f);
    let t = f - a;
    let pixel = STEP / vec2f(textureDimensions(past));
    // What moved through here was on one side before, and is on the other side after.
    // So try lines through this place. Those with the same at both ends count the most,
    // and bright ones more than dark ones. Two directions are enough to find an edge,
    // whichever way it goes.
    var sum = vec4f(0.0);
    for (var i = -TRIES; i <= TRIES; i++) {
        for (var k = select(0, 1, i == 0); k < 2; k++) {
            let way = f32(i) * pixel * vec2f(f32(k), f32(1 - k));
            let now = kept(uv - way * t, a);
            // One with nothing at this end would hardly count, so save the other look.
            if i != 0 && bright(now) < 0.004 {
                continue;
            }
            let old = kept(uv + way * (1.0 - t), a + 1.0);
            let apart = dot(abs(now - old), vec3f(1.0));
            let both = min(bright(now), bright(old));
            let fits = 12.0 * min(both, 1.0) - 14.0 * apart - 0.5 * f32(abs(i));
            sum += vec4f(mix(now, old, t), 1.0) * exp(max(fits, -60.0));
        }
    }
    return sum.rgb / sum.a;
}
