// The gas of a nebula about the place where ships arrive in it, followed along the view ray: its
// billows, lit by the star near by and by what they are made of, and its globules, where no light
// comes through. How thick it is anywhere is worked out as in `mmo_protocol::gas`: keep the two
// alike.

#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::view

struct Gas {
    // From the scene to the gas's own axes and metres.
    into: mat4x4<f32>,
    // xyz: where in the noise it is cut out, w: how wide its billows are.
    seed: vec4<f32>,
    // xyz: the way to the star, w: how far the gas goes.
    star: vec4<f32>,
    // rgb: the light of its thin parts, a: how much light passes through.
    thin: vec4<f32>,
    // rgb: the light of its thick parts, a: how many steps to take.
    thick: vec4<f32>,
    // rgb: the star's light on the dust, a: whether the finest billows are drawn.
    lit: vec4<f32>,
    // xyz: the middle of each globule, w: its radius.
    globules: array<vec4<f32>, 5>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> gas: Gas;

// The noise's corners, drawn once and for all (`mmo_protocol::gas::lattice`), 64 along each axis.
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var corners: texture_3d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var corners_sampler: sampler;

fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return textureSampleLevel(corners, corners_sampler, (i + u + 0.5) / 64.0, 0.0).r;
}

const ASIDE = mat3x3<f32>(0.6, 0.64, -0.48, -0.8, 0.48, -0.36, 0.0, 0.6, 0.8);

fn veil(at: vec3<f32>, fine: bool) -> f32 {
    let far = length(at) / gas.star.w;
    let clear = smoothstep(0.02, 0.1, far) * (1.0 - smoothstep(0.6, 1.0, far));
    if (clear <= 0.0) {
        return 0.0;
    }
    var q = at / gas.seed.w + gas.seed.xyz;
    let bend = noise(q * 0.7 + 11.0) * 1.4;
    q = vec3(q.x + bend, q.y * 1.6 + bend * 0.4, q.z - bend * 0.6);
    var n = noise(q) * 0.58;
    // (Nothing more could make a cloud of it.)
    if (n < 0.08) {
        return 0.0;
    }
    n += noise(q * 2.3 + 7.0) * 0.28;
    n += select(0.07, noise(q * 5.1 + 3.0) * 0.14, fine);
    if (fine && gas.lit.a > 0.5) {
        // Finer than what is taken: threads and shreds, for the eye only.
        // (Turned aside, for the noise's own squares not to show.)
        let r = ASIDE * q;
        let thread = 1.0 - abs(noise(r * 9.0 + vec3(5.0, bend * 2.5, -bend)) * 2.0 - 1.0);
        n += (thread * thread - 0.42) * 0.13;
        n += (noise(r.yzx * 19.0 + 5.0) - 0.5) * 0.06 + (noise(r.zxy * 41.0 + 9.0) - 0.5) * 0.035;
    }
    return smoothstep(0.5, 0.78, n) * clear;
}

// A globule as it is taken: a plain ball.
fn ball(at: vec3<f32>) -> f32 {
    var most = 0.0;
    for (var k = 0; k < 5; k++) {
        let g = gas.globules[k];
        most = max(most, 1.0 - smoothstep(0.35, 1.0, length(at - g.xyz) / g.w));
    }
    return most;
}

fn globule(place: vec3<f32>) -> f32 {
    var near = false;
    for (var k = 0; k < 5; k++) {
        near = near || distance(place, gas.globules[k].xyz) < gas.globules[k].w + 1100.0;
    }
    if (!near) {
        return 0.0;
    }
    // (Their edges are torn, for the eye only.)
    let q = place * 0.0011;
    let torn = vec3(noise(q + 3.0), noise(q + 17.0), noise(q + 41.0)) - 0.5;
    return ball(place + torn * 1100.0 + (noise(place * 0.0045) - 0.5) * 260.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let eye = (gas.into * vec4(view.world_position, 1.0)).xyz;
    let ray = normalize((gas.into * vec4(in.world_position.xyz, 1.0)).xyz - eye);
    let reach = gas.star.w;
    let b = dot(eye, ray);
    let c = dot(eye, eye) - reach * reach;
    let h = b * b - c;
    if (h <= 0.0) {
        discard;
    }
    let from_ = max(-b - sqrt(h), 0.0);
    let to = -b + sqrt(h);
    if (to <= from_) {
        discard;
    }
    let steps = i32(gas.thick.a);
    // Each pixel starts a little farther than the next: grain, rather than sheets.
    let grain = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2(0.06711056, 0.00583715))));
    // The star's light goes round the grains of dust more than it comes back.
    let toward = dot(ray, gas.star.xyz);
    let forward = 0.45 + 0.35 * pow(0.5 + 0.5 * toward, 6.0) + 0.2 * toward * toward;
    var light = vec3(0.0);
    var left = 1.0;
    var before = from_;
    for (var i = 0; i < steps; i++) {
        // Steps longer the farther: near billows are seen well, far ones cost little.
        let u = (f32(i) + 1.0) / f32(steps);
        let next = from_ + (to - from_) * u * (0.35 + 0.65 * u);
        let long_ = next - before;
        let at = eye + ray * (before + long_ * grain);
        before = next;
        let v = veil(at, true);
        let g = globule(at) * (0.75 + 0.5 * v);
        if (v + g < 0.004) {
            continue;
        }
        // How much of the star's light comes here, by what stands toward it.
        let shade = exp(-2.6 * (veil(at + gas.star.xyz * gas.seed.w * 0.16, false)) - 3.0 * ball(at + gas.star.xyz * 700.0));
        // Thin parts shine by what lights them; the thick ones are dark within, lit on their edges.
        let deep = smoothstep(0.55, 1.0, v);
        // Some of it is well lit, some hardly.
        let lamp = noise(at / gas.seed.w * 0.62 + gas.seed.zxy + 29.0);
        let bright = mix(0.22, 1.7, smoothstep(0.25, 0.78, lamp));
        let own = mix(gas.thin.rgb, gas.thick.rgb, smoothstep(0.1, 0.6, v)) * v * bright * (1.0 - deep * 0.72) * (0.35 + 0.65 * shade) * (1.0 - g * 0.95)
            + gas.lit.rgb * bright * (v * 0.6 * (1.0 - deep * 0.5) + g * 0.12) * forward * shade;
        let stopped = 1.0 - exp(-(v * gas.thin.a + g * 9.0) * long_ / gas.seed.w * 3.0);
        light += left * stopped * own / max(v + g, 0.05);
        left *= 1.0 - stopped;
        if (left < 0.02) {
            break;
        }
    }
    return vec4(light, 1.0 - left);
}
