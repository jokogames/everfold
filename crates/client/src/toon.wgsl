// The drawn style (`toon.rs`), over the view before the visor's glass (`lens.wgsl`): light in
// steps, pastel colours, and ink along the outlines. The sky keeps its own light: only what has a
// depth is drawn so.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Toon {
    // How wide a pixel is one unit ahead, how strong the ink is, how many pixels wide, and how many
    // pixels make one of a small screen (none: the style is off).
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

// The same, to the side of a thing this near: a lone pixel through which what lies behind shows is no
// edge.
fn beside(at: vec2<i32>, way: vec2<i32>, wide: i32, most: vec2<i32>, near: f32) -> f32 {
    let there = nearness(at + way * wide, most);
    let next = nearness(at + way * (wide + 1), most);
    return select(there, near, there < near * 0.9 && next > near * 0.9);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    var at = vec2<i32>(in.position.xy);
    let most = vec2<i32>(textureDimensions(screen)) - 1;
    // Between two faces that only touch, a lone pixel may show what lies behind: it takes after its
    // neighbours, or it would come out as a dark speck.
    let here = nearness(at, most);
    let sides = vec4<f32>(
        nearness(at + vec2<i32>(1, 0), most), nearness(at - vec2<i32>(1, 0), most),
        nearness(at + vec2<i32>(0, 1), most), nearness(at - vec2<i32>(0, 1), most),
    );
    let least = min(min(sides.x, sides.y), min(sides.z, sides.w));
    let greatest = max(max(sides.x, sides.y), max(sides.z, sides.w));
    if least > here * 1.05 && greatest < least * 1.1 {
        at.x += select(1, -1, at.x == most.x);
    }
    let whole = textureLoad(screen, at, 0);
    let near = nearness(at, most);
    if near * SKY < 1.0 {
        return whole;
    }

    // What is alike around, on the same thing, is made one: the grain of the textures would come
    // out as specks at the edge of each step.
    var sum = whole.rgb;
    var weight = 1.0;
    let own = sqrt(max(luma(whole.rgb), 0.0));
    for (var k = 0; k < 8; k++) {
        let turn = f32(k) * 0.7853982 + 0.39;
        let reach = toon.how.w * select(1.6, 3.1, k % 2 == 0);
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
    // Worlds seen from space lie in full sunlight: their steps are taken among the brightest.
    let world = smoothstep(1.0e4, 1.0e6, 1.0 / near);
    let level = pow(min(light * mix(1.0, 0.86, world), 1.0), mix(0.88, 1.7, world)) * STEPS;
    let steps = (floor(level) + smoothstep(0.5 - SOFT, 0.5 + SOFT, fract(level))) / STEPS;
    // Some of the light goes on between the steps, or whatever lies in the shade would be of one piece.
    let step_of = mix(steps, level / STEPS, 0.3);

    // Pastel: no black but where there is no light at all, colours milky, the shade leaning to
    // lavender and the light to cream.
    let lit = smoothstep(0.01, 0.12, light);
    let pale = mix(step_of, 0.09 + 0.8 * step_of, lit);
    let hue = pow(seen / max(light, 0.02), vec3<f32>(mix(1.0, 1.5, world)));
    var drawn = pale * mix(vec3<f32>(1.0), clamp(hue, vec3<f32>(0.0), vec3<f32>(1.9)), 0.78);
    drawn = mix(drawn, vec3<f32>(pale), 0.08) + vec3<f32>(0.03) * lit * (1.0 - step_of);
    drawn *= mix(vec3<f32>(0.97, 0.92, 1.1), vec3<f32>(1.1, 1.0, 0.86), smoothstep(0.25, 0.85, step_of));
    var out = pow(clamp(drawn, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
    // Lamps, neons and the star shine as they do.
    let bright = max(whole.r, max(whole.g, whole.b));
    let shines = smoothstep(mix(1.0, 4.0, world), mix(1.8, 6.0, world), bright);
    out = mix(out, whole.rgb, shines);

    if toon.how.y > 0.0 {
        // Finer on what is far, or the far towers would be all ink; full round a whole world.
        let far = smoothstep(30.0, 300.0, 1.0 / near) * (1.0 - world);
        let wide = i32(max(round(toon.how.z * mix(1.0, 0.4, far)), 1.0));
        let l = beside(at, vec2<i32>(-1, 0), wide, most, near);
        let r = beside(at, vec2<i32>(1, 0), wide, most, near);
        let u = beside(at, vec2<i32>(0, -1), wide, most, near);
        let d = beside(at, vec2<i32>(0, 1), wide, most, near);
        // An outline: what is around lies well behind (the ink is on the nearer side alone). The
        // nearness being even across a flat face, its bend tells a true edge from a slant.
        let bend = max(2.0 * near - l - r, 2.0 * near - u - d) / near;
        let outline = smoothstep(0.06, 0.16, bend);
        // A ridge: two faces meet. Near ones only, or the far blocks would be all ink.
        let ridge = smoothstep(0.5, 1.1, abs(bend) / (toon.how.x * f32(wide)));
        let close = 1.0 - smoothstep(0.02, 0.07, 1.0 / near * toon.how.x);
        let ink = max(outline, ridge * close * 0.55) * toon.how.y;
        out = mix(out, out * vec3<f32>(0.2, 0.16, 0.3), ink * (1.0 - shines));
    }
    return vec4<f32>(out, whole.a);
}
