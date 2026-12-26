// The glow of the Milky Way's uncatalogued stars, from a map worked out from the model of the
// galaxy (`mmo_protocol::milkyway`), in the game's frame: u the longitude about +y from +x toward
// −z, v from +y down to −y. The map holds square roots, taken back a little less than squared (faint glows stay seen); it is somewhat desaturated, as the
// eye sees faint light.

#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::view

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var map: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var map_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var<uniform> light: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var<uniform> rush: vec4<f32>;

// How much the light of a black body as hot as the Sun gains in red, green and blue when shifted
// by `d` (over 1: to the blue), made less of (an eye does the same), most of all where
// the whole sky crowds ahead.
fn gain(d: f32) -> vec3<f32> {
    let x = vec3<f32>(3.93, 4.36, 5.16);
    let k = (exp(x) - 1.0) / (exp(min(x / d, vec3<f32>(40.0))) - 1.0);
    return pow(k, mix(vec3<f32>(0.45), vec3<f32>(0.14), step(vec3<f32>(1.0), k)));
}

const PI: f32 = 3.14159265;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var d = normalize(in.world_position.xyz - view.world_position);
    // From a ship near the speed of light, what is seen that way is truly farther aside.
    let beta = length(rush.xyz);
    var shifted = vec3<f32>(1.0);
    if beta > 1e-4 {
        let ahead = rush.xyz / beta;
        let mu = dot(d, ahead);
        let slow = (1.0 - beta * mu) / sqrt(1.0 - beta * beta);
        d = normalize(ahead * ((mu - beta) / (1.0 - beta * mu)) + (d - ahead * mu) / slow);
        shifted = gain(1.0 / slow);
    }
    let u = fract(atan2(-d.z, d.x) / (2.0 * PI));
    let v = acos(clamp(d.y, -1.0, 1.0)) / PI;
    let s = textureSampleLevel(map, map_sampler, vec2<f32>(u, v), 0.0).rgb;
    let c = pow(s, vec3<f32>(1.6));
    let grey = dot(c, vec3<f32>(0.3, 0.5, 0.2));
    return vec4<f32>(mix(vec3<f32>(grey), c, 0.45) * shifted * light.x, 1.0);
}
