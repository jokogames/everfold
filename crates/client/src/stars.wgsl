// The stars of the sky: each a small square, all its corners at the star's place on the sky's
// sphere, opened on screen to the size its light deserves and drawn as a soft point.
//
// A star's light is 10^(-0.4 (m - m1)) times that of a star of magnitude m1 (`light.y`), drawn as
// one pixel. The point grows slowly with its light (as the eye and a camera see bright stars
// larger), and what does not go into its size goes into its brightness, so the light a star sends
// stays its own; the brightest overflow into the bloom.

#import bevy_pbr::mesh_functions::{get_world_from_local, mesh_position_local_to_clip}
#import bevy_pbr::mesh_view_bindings::view

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> light: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var<uniform> rush: vec4<f32>;

// How much the light of a black body as hot as the Sun gains in red, green and blue when shifted
// by `d` (over 1: to the blue), made less of (an eye does the same), most of all where
// the whole sky crowds ahead.
fn gain(d: f32) -> vec3<f32> {
    let x = vec3<f32>(3.93, 4.36, 5.16);
    let k = (exp(x) - 1.0) / (exp(min(x / d, vec3<f32>(40.0))) - 1.0);
    return pow(k, mix(vec3<f32>(0.45), vec3<f32>(0.14), step(vec3<f32>(1.0), k)));
}

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) corner: vec2<f32>,
    @location(5) star: vec4<f32>,
};

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) color: vec3<f32>,
};

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    let world_from_local = get_world_from_local(v.instance_index);
    // Seen from a ship near the speed of light, it is nearer the way ahead, and shifted.
    let beta = length(rush.xyz);
    var place = v.position;
    var shifted = vec3<f32>(1.0);
    var bright = 1.0;
    if beta > 1e-4 {
        let ahead = rush.xyz / beta;
        let far = length(v.position);
        let n = v.position / far;
        let mu = dot(n, ahead);
        let d = (1.0 + beta * mu) / sqrt(1.0 - beta * beta);
        place = normalize(ahead * ((mu + beta) / (1.0 + beta * mu)) + (n - ahead * mu) / d) * far;
        shifted = gain(d);
        bright = max(shifted.r, max(shifted.g, shifted.b));
        shifted /= bright;
    }
    var clip = mesh_position_local_to_clip(world_from_local, vec4<f32>(place, 1.0));
    let flux = pow(10.0, -0.4 * (v.star.w - light.y)) * light.x * bright;
    // Pixels from the centre to the square's edge; the point's own falloff fits within.
    let radius = clamp(1.25 * pow(max(flux, 1e-6), 0.17), 1.25, 7.0);
    let peak = flux * 2.0 / (radius * radius);
    clip = vec4<f32>(clip.xy + v.corner * radius * 2.0 / view.viewport.zw * clip.w, clip.zw);
    out.clip = clip;
    out.corner = v.corner;
    // (Their colours deeper than an eye sees them: as a long exposure does.)
    out.color = pow(v.star.rgb, vec3<f32>(1.6)) * shifted * min(peak, 40.0);
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let r2 = dot(in.corner, in.corner);
    let glow = exp(-5.0 * r2) * step(r2, 1.0);
    return vec4<f32>(in.color * glow, 0.0);
}
