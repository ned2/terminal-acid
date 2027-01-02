// What a component saw underneath in the last two seconds or so, for those that call
// earlier(). `me` tells how to find a moment in it.

@group(0) @binding(9) var past: texture_2d_array<f32>;

// Where in `past` the picture is that came so many before the newest. Work this out
// once for many looks, and without %, which is as slow as several looks.
fn place_of(back: f32) -> i32 {
    let i = i32(me.newest) - i32(min(back, max(me.kept - 1.0, 0.0)));
    return i + select(0, i32(textureNumLayers(past)), i < 0);
}

// A kept picture at a place from 0 to 1, with its light from 0 to 1 as
// remember.wgsl put it in. freed() undoes that.
fn squeezed(uv: vec2f, place: i32) -> vec3f {
    return textureSampleLevel(past, smp, uv, place, 0.0).rgb;
}

fn freed(c: vec3f) -> vec3f {
    return c / max(1.0 - max(c.r, max(c.g, c.b)), 0.02);
}

fn kept(uv: vec2f, back: f32) -> vec3f {
    return freed(squeezed(uv, place_of(back)));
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
    const TRIES: i32 = 5; // each way
    const STEP: f32 = 2.0; // in pixels of a kept picture
    let f = pictures_ago(seconds);
    if f <= 0.0 || me.kept < 1.0 {
        return earlier(p, seconds);
    }
    let uv = p / aspect() * 0.5 + 0.5;
    let t = fract(f);
    let a = place_of(floor(f));
    let b = place_of(floor(f) + 1.0);
    let pixel = STEP / vec2f(textureDimensions(past));
    // What moved through here was on one side before, and is on the other side after.
    // So try lines through this place. Those with the same at both ends count the most,
    // and bright ones more than dark ones. Two directions are enough to find an edge,
    // whichever way it goes.
    var sum = vec4f(0.0);
    for (var i = -TRIES; i <= TRIES; i++) {
        for (var k = select(0, 1, i == 0); k < 2; k++) {
            let way = f32(i) * pixel * vec2f(f32(k), f32(1 - k));
            let now = squeezed(uv - way * t, a);
            // One with nothing at this end would hardly count, so save the other look.
            if i != 0 && bright(now) < 0.004 {
                continue;
            }
            let old = squeezed(uv + way * (1.0 - t), b);
            let apart = dot(abs(now - old), vec3f(1.0));
            // Above this, brighter is no better, or white things would grow and flash.
            let both = min(min(bright(now), bright(old)), 0.35);
            let fits = 26.0 * both - 24.0 * apart - 0.5 * f32(abs(i));
            sum += vec4f(mix(now, old, t), 1.0) * exp(max(fits, -60.0));
        }
    }
    return freed(sum.rgb / sum.a);
}
