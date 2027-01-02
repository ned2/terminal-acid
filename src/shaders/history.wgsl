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
    const REACH: f32 = 4.0; // pixels of a kept picture
    let f = pictures_ago(seconds);
    if f <= 0.0 || me.kept < 1.0 {
        return earlier(p, seconds);
    }
    let uv = p / aspect() * 0.5 + 0.5;
    let a = floor(f);
    let step = REACH / vec2f(textureDimensions(past));
    let x = vec2f(step.x, 0.0);
    let y = vec2f(0.0, step.y);
    let now = vec4f(bright(kept(uv - x, a)), bright(kept(uv + x, a)), bright(kept(uv - y, a)), bright(kept(uv + y, a)));
    let b = a + 1.0;
    let old = vec4f(bright(kept(uv - x, b)), bright(kept(uv + x, b)), bright(kept(uv - y, b)), bright(kept(uv + y, b)));
    // Where it gets brighter both in time and to one side, it came from there.
    let slope = 0.25 * (now.yw - now.xz + old.yw - old.xz);
    let change = 0.25 * dot(old - now, vec4f(1.0));
    let way = clamp(-change * slope / (dot(slope, slope) + 0.0004), vec2f(-2.0), vec2f(2.0)) * step;
    let t = fract(f);
    return mix(kept(uv - way * t, a), kept(uv + way * (1.0 - t), b), t);
}
