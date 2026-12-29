// A galaxy seen from outside: a square of the sky with its picture, worked out from its shape
// (`mmo_protocol::afar`). The picture holds square roots.

#import bevy_pbr::mesh_functions::{get_world_from_local, mesh_position_local_to_clip}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var picture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var picture_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var<uniform> light: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var<uniform> rush: vec4<f32>;

// `MAP_MOST` of `mmo_protocol::milkyway`.
const MOST: f32 = 2.0;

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
    @location(2) within: vec2<f32>,
};

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) within: vec2<f32>,
    @location(1) shifted: vec3<f32>,
};

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    // Seen from a ship near the speed of light, it is nearer the way ahead, and shifted.
    let beta = length(rush.xyz);
    var place = v.position;
    out.shifted = vec3<f32>(1.0);
    if beta > 1e-4 {
        let ahead = rush.xyz / beta;
        let far = length(v.position);
        let n = v.position / far;
        let mu = dot(n, ahead);
        let d = (1.0 + beta * mu) / sqrt(1.0 - beta * beta);
        place = normalize(ahead * ((mu + beta) / (1.0 + beta * mu)) + (n - ahead * mu) / d) * far;
        out.shifted = gain(d);
    }
    out.clip = mesh_position_local_to_clip(
        get_world_from_local(v.instance_index),
        vec4<f32>(place, 1.0),
    );
    out.within = v.within;
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let s = textureSample(picture, picture_sampler, in.within).rgb;
    let c = s * s * MOST;
    let grey = dot(c, vec3<f32>(0.3, 0.5, 0.2));
    // (No edge to the square, however faint.)
    let aside = length(in.within * 2.0 - 1.0);
    let fade = 1.0 - smoothstep(0.75, 1.0, aside);
    return vec4<f32>(mix(vec3<f32>(grey), c, 0.55) * in.shifted * light.x * fade, 0.0);
}
