// Dug rock: strata and grain, and the veins in it. A vein's edge is where the strength carried by the
// vertices crosses zero, looked at point by point: it is as fine as the picture, whatever the mesh.

#import bevy_pbr::pbr_fragment::pbr_input_from_standard_material
#import bevy_pbr::forward_io::{VertexOutput, FragmentOutput}
#import bevy_pbr::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing}

struct Ores {
    // For each mineral: rgb and how much of a metal; its second hue and how rough; the light it
    // gives.
    looks: array<vec4<f32>, 60>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> ores: Ores;

// The grain comes round again every 64 metres (`dig/mesh.rs`): `per` cells a metre.
fn hash(cell: vec3<f32>, per: f32) -> f32 {
    let again = 64.0 * per;
    let c = cell - floor(cell / again) * again;
    var q = fract(c * vec3(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(at: vec3<f32>, per: f32) -> f32 {
    let p = at * per;
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash(i, per), hash(i + vec3(1.0, 0.0, 0.0), per), u.x);
    let b = mix(hash(i + vec3(0.0, 1.0, 0.0), per), hash(i + vec3(1.0, 1.0, 0.0), per), u.x);
    let c = mix(hash(i + vec3(0.0, 0.0, 1.0), per), hash(i + vec3(1.0, 0.0, 1.0), per), u.x);
    let d = mix(hash(i + vec3(0.0, 1.0, 1.0), per), hash(i + vec3(1.0, 1.0, 1.0), per), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

// How rough the rock is at a point: what its light is bent by.
fn bumps(at: vec3<f32>) -> f32 {
    return noise(at, 4.0) * 0.55 + noise(at, 13.0) * 0.3 + noise(at, 37.0) * 0.15;
}

// The facets of a crystal: which one a point is in (its nearest seed), a number of its own.
fn facet(at: vec3<f32>, per: f32) -> vec3<f32> {
    let p = at * per;
    let i = floor(p);
    var nearest = 9.0;
    var own = vec3(0.0);
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            for (var z = -1; z <= 1; z++) {
                let c = i + vec3(f32(x), f32(y), f32(z));
                let h = hash(c, per);
                let k = fract(h * vec3(1.0, 57.31, 113.97));
                let off = c + k - p;
                let far = dot(off, off);
                if (far < nearest) {
                    nearest = far;
                    own = fract(h * vec3(31.7, 71.3, 17.9));
                }
            }
        }
    }
    return own;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let mineral = i32(clamp(floor(in.uv.x + 0.001), 0.0, 19.0));
    let whole = clamp((in.uv.x - f32(mineral)) / 0.9, 0.0, 1.0);
    let at = vec3(in.uv_b.x, in.color.a, in.uv_b.y);
    var color = in.color.rgb;
    var rough = 0.92;
    var metal = 0.0;
    var light = vec3(0.0);
    var normal = pbr.N;

    let bare = 1.0 - whole;
    if (bare > 0.01) {
        // Far off, the finest of it is lost.
        let wide = length(fwidth(at));
        let near = 1.0 - smoothstep(0.03, 0.25, wide);
        let grain = bumps(at);
        // Layers laid one over another, a little folded.
        let fold = noise(at, 0.25) * 2.4 + noise(at, 1.0) * 0.5;
        let layer = noise(vec3(0.5, at.y + fold, 0.5), 2.0);
        color *= mix(1.0, 0.62 + 0.5 * grain + 0.42 * layer, bare);

        // The slope of the bumps, along the surface.
        let e = 0.012;
        let slope = vec3(
            bumps(at + vec3(e, 0.0, 0.0)) - grain,
            bumps(at + vec3(0.0, e, 0.0)) - grain,
            bumps(at + vec3(0.0, 0.0, e)) - grain,
        ) / e;

        let edge = in.uv.y + (noise(at, 9.0) - 0.5) * 0.09 + (noise(at, 31.0) - 0.5) * 0.03;
        let soft = max(fwidth(edge), 0.004);
        let vein = smoothstep(-soft, soft, edge) * bare;
        // The rock is stained and dark where it meets the vein.
        let rim = (1.0 - smoothstep(0.0, 0.11, abs(edge))) * bare;
        color *= 1.0 - 0.4 * rim * (1.0 - vein);

        let one = ores.looks[mineral * 3];
        let two = ores.looks[mineral * 3 + 1];
        let glow = ores.looks[mineral * 3 + 2].rgb;
        // A whole crystal (`Rock::vein`) has few facets, wide and smooth, and light in its depth.
        let clear = smoothstep(1.1, 1.5, in.uv.y);
        let own = mix(facet(at, 11.0), facet(at, 2.2), clear);
        let hue = smoothstep(0.3, 0.75, noise(at, 3.0) * 0.65 + own.y * 0.35);
        let ore = mix(one.rgb, two.rgb, hue) * (0.78 + 0.44 * own.x);
        color = mix(color, ore, vein);
        metal = one.a * vein;
        rough = mix(rough, clamp(two.a + (own.z - 0.5) * 0.25, 0.08, 1.0), vein);
        light = glow * (0.55 + 0.9 * own.x) * vein;
        let across = 1.0 - clamp(dot(normal, pbr.V), 0.0, 1.0);
        light += ore * clear * (0.03 + 0.2 * across * across + 0.07 * own.y);

        // Along the ground's own axes: near enough to the scene's for a grain without a way.
        let bent = mix(slope * 0.026, (own - 0.5) * mix(0.85, 0.3, clear), vein * 0.75) * near * bare;
        normal = normalize(normal - (bent - normal * dot(bent, normal)));
    }

    pbr.material.base_color = vec4(color, 1.0);
    pbr.material.perceptual_roughness = rough;
    pbr.material.metallic = metal;
    pbr.material.emissive = vec4(light, pbr.material.emissive.a);
    pbr.N = normal;

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
    return out;
}
