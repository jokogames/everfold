// The drawn style (`toon.rs`), over the view before the visor's glass (`lens.wgsl`): light in
// steps, pastel colours, and ink along the outlines. The sky keeps its own light: only what has a
// depth is drawn so.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Toon {
    // How wide a pixel is one unit ahead, how strong the ink is, how many pixels wide, whether the
    // style is on.
    how: vec4<f32>,
}

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var depths: texture_2d<f32>;
@group(0) @binding(2) var<uniform> toon: Toon;

// The camera's near plane, and how far things are things: beyond lie the stars (`sky.rs`).
const NEAR: f32 = 0.1;
const SKY: f32 = 1.0e14;
// Steps of light, and how soft the way from one to the next is.
const STEPS: f32 = 5.0;
const SOFT: f32 = 0.12;

// One over how far a pixel is: even across any flat face, whatever its slant.
fn nearness(at: vec2<i32>, most: vec2<i32>) -> f32 {
    return textureLoad(depths, clamp(at, vec2<i32>(0), most), 0).r / NEAR;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let at = vec2<i32>(in.position.xy);
    let most = vec2<i32>(textureDimensions(screen)) - 1;
    let whole = textureLoad(screen, at, 0);
    let near = nearness(at, most);
    if near * SKY < 1.0 {
        return whole;
    }

    // What is alike around, on the same thing, is made one: the grain of the textures would come
    // out as specks at the edge of each step.
    let wide = i32(toon.how.z);
    var sum = whole.rgb;
    var weight = 1.0;
    let own = sqrt(max(luma(whole.rgb), 0.0));
    for (var k = 0; k < 8; k++) {
        let turn = f32(k) * 0.7853982 + 0.39;
        let reach = f32(wide) * select(1.6, 3.1, k % 2 == 0);
        let there = clamp(at + vec2<i32>(round(vec2<f32>(cos(turn), sin(turn)) * reach)), vec2<i32>(0), most);
        let c = textureLoad(screen, there, 0).rgb;
        let alike = 1.0 - smoothstep(0.04, 0.12, abs(sqrt(max(luma(c), 0.0)) - own));
        let same = step(abs(nearness(there, most) - near), near * 0.05);
        sum += c * alike * same;
        weight += alike * same;
    }
    let c = max(sum / weight, vec3<f32>(0.0));

    // As the eye tells lights apart, not as they add up.
    let seen = pow(c, vec3<f32>(1.0 / 2.2));
    let light = pow(luma(c), 1.0 / 2.2);
    let level = min(light, 1.0) * STEPS;
    let step_of = (floor(level) + smoothstep(0.5 - SOFT, 0.5 + SOFT, fract(level))) / STEPS;

    // Pastel: no black but where there is no light at all, colours milky, the shade leaning to
    // lavender and the light to cream.
    let lit = smoothstep(0.02, 0.16, light);
    let pale = mix(step_of, 0.24 + 0.72 * step_of, lit);
    let hue = seen / max(light, 0.02);
    var drawn = pale * mix(vec3<f32>(1.0), clamp(hue, vec3<f32>(0.0), vec3<f32>(2.2)), 0.82);
    drawn = mix(drawn, vec3<f32>(pale), 0.08) + vec3<f32>(0.05) * lit * (1.0 - step_of);
    drawn *= mix(vec3<f32>(0.95, 0.93, 1.12), vec3<f32>(1.03, 1.0, 0.95), step_of);
    var out = pow(clamp(drawn, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
    // Lamps, neons and the star shine as they do.
    let bright = max(whole.r, max(whole.g, whole.b));
    out = mix(out, whole.rgb, smoothstep(1.0, 1.8, bright));

    if toon.how.y > 0.0 {
        let l = nearness(at - vec2<i32>(wide, 0), most);
        let r = nearness(at + vec2<i32>(wide, 0), most);
        let u = nearness(at - vec2<i32>(0, wide), most);
        let d = nearness(at + vec2<i32>(0, wide), most);
        // An outline: what is around lies well behind (the ink is on the nearer side alone). The
        // nearness being even across a flat face, its bend tells a true edge from a slant.
        let bend = max(2.0 * near - l - r, 2.0 * near - u - d) / near;
        let outline = smoothstep(0.06, 0.16, bend);
        // A ridge: two faces meet. Near ones only, or the far blocks would be all ink.
        let ridge = smoothstep(0.5, 1.1, abs(bend) / (toon.how.x * toon.how.z));
        let close = 1.0 - smoothstep(0.02, 0.07, 1.0 / near * toon.how.x);
        let ink = max(outline, ridge * close * 0.55) * toon.how.y;
        out = mix(out, out * vec3<f32>(0.2, 0.16, 0.3), ink * (1.0 - smoothstep(1.0, 1.8, bright)));
    }
    return vec4<f32>(out, whole.a);
}
