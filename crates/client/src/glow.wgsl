// The glow of the Milky Way's uncatalogued stars, its dust and its clouds, from a map worked out from
// the model of the galaxy (`mmo_protocol::milkyway`, `sky_map_direction`): across, the galactic
// longitude, its middle at the galaxy's; down, from the galaxy's north to its south, the rows
// crowded near its plane. The map holds square roots.

#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::view

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var map: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var map_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var<uniform> light: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var<uniform> rush: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var<uniform> axes: mat4x4<f32>;

// How much the light of a black body as hot as the Sun gains in red, green and blue when shifted
// by `d` (over 1: to the blue), made less of (an eye does the same), most of all where
// the whole sky crowds ahead.
fn gain(d: f32) -> vec3<f32> {
    let x = vec3<f32>(3.93, 4.36, 5.16);
    let k = (exp(x) - 1.0) / (exp(min(x / d, vec3<f32>(40.0))) - 1.0);
    return pow(k, mix(vec3<f32>(0.45), vec3<f32>(0.14), step(vec3<f32>(1.0), k)));
}

const PI: f32 = 3.14159265;
// `MAP_CROWD` and `MAP_MOST` of `mmo_protocol::milkyway`.
const CROWD: f32 = 1.5;
const MOST: f32 = 2.0;

// The stars too many and too faint to be told apart: not quite an even light.
fn hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn speckle(d: vec3<f32>) -> f32 {
    let p = d * 760.0 + 900.0;
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash(i), hash(i + vec3(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash(i + vec3(0.0, 1.0, 0.0)), hash(i + vec3(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash(i + vec3(0.0, 0.0, 1.0)), hash(i + vec3(1.0, 0.0, 1.0)), u.x);
    let e = mix(hash(i + vec3(0.0, 1.0, 1.0)), hash(i + vec3(1.0, 1.0, 1.0)), u.x);
    let n = mix(mix(a, b, u.y), mix(c, e, u.y), u.z);
    return 0.86 + 1.5 * n * n * n * n;
}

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
    let g = (axes * vec4<f32>(d, 0.0)).xyz;
    let u = fract(atan2(g.y, g.x) / (2.0 * PI) + 0.5);
    // (By latitude, a quarter turn at 1, in another galaxy: `afar::by_latitude`.)
    let up = select(g.z, atan2(g.z, length(g.xy)) * 2.0 / PI, light.y > 0.5);
    let v = 0.5 - 0.5 * up * (1.0 + CROWD) / (abs(up) + CROWD);
    let s = textureSampleLevel(map, map_sampler, vec2<f32>(u, v), 0.0).rgb;
    let c = s * s * MOST;
    let grey = dot(c, vec3<f32>(0.3, 0.5, 0.2));
    // (A fine grain, for the darkest shades not to be seen as steps.)
    let grain = (fract(52.98 * fract(dot(in.position.xy, vec2(0.0671, 0.00584)))) - 0.5) / 700.0;
    let lit = mix(vec3<f32>(grey), c, 0.55) * speckle(g) * shifted * light.x;
    return vec4<f32>(max(lit + grain * sqrt(max(lit, vec3<f32>(0.0))), vec3<f32>(0.0)), 1.0);
}
