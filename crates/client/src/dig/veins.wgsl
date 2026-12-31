// The veins a pulse of the scanner met, seen through the rock (`dig/veins.rs`): lit as the pulse gets to
// them, brighter at their edges, gone little by little.

#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::view

struct Seen {
    // How far the pulse is, how far it hears (metres), how much is left of it all, seconds.
    how: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> seen: Seen;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // The veil before the eye: all the rest goes dark, so that what is lit stands out on any ground, in
    // full sun too.
    if (in.color.a < 0.0) {
        let dark = 0.62 * seen.how.z * smoothstep(0.0, 0.7, seen.how.w);
        return vec4(vec3(0.012, 0.010, 0.030) * dark, dark);
    }
    // (How far from where the pulse left, in the alpha of the colour.)
    let far = in.color.a * 100.0;
    let past = seen.how.x - far;
    if (past < 0.0) {
        discard;
    }
    let to_eye = normalize(view.world_position - in.world_position.xyz);
    let rim = pow(1.0 - abs(dot(normalize(in.world_normal), to_eye)), 1.6);
    let flash = exp(-past * 0.35);
    // Rings going out along the veins, slowly.
    let ring = smoothstep(0.86, 1.0, sin(far * 2.4 - seen.how.w * 3.0));
    let near = mix(1.0, 0.5, clamp(far / max(seen.how.y, 1.0), 0.0, 1.0));
    let alpha = clamp((0.34 + 0.5 * rim + 0.14 * ring + 0.4 * flash) * near, 0.0, 0.92) * seen.how.z;
    let color = mix(in.color.rgb, vec3(1.0), clamp(0.3 * rim + 0.5 * flash, 0.0, 0.7));
    return vec4(color * alpha * 1.15, alpha);
}
