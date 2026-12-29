//! The gas of the nebulae one flies into ([`mmo_protocol::gas`]) as it is seen: billows
//! kilometres thick and dark globules round the place where ships arrive, drawn by `gas.wgsl` on a
//! sphere seen from within (what is nearer than its far side stands before it, crisp). It is the
//! cloud the sky shows from afar, by the light its kind truly has: red where hot stars light
//! hydrogen, blue where dust sends a star's light back, brown and dark where nothing shines yet.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use mmo_protocol::gas::{BILLOW, Banks, GLOBULES, REACH, TILE, banks, lattice};
use mmo_protocol::nav::Frame;
use mmo_protocol::nebulae::Glow;

use crate::graphics::Graphics;
use crate::sky::MainCamera;
use crate::space::Cosmos;
use crate::system::Frames;
use crate::{InGame, Screen};

pub struct GasPlugin;

impl Plugin for GasPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "gas.wgsl");
        app.add_plugins(MaterialPlugin::<GasMaterial>::default())
            .insert_resource(Clear(1.0))
            .add_systems(Update, settle.run_if(in_state(Screen::Playing)))
            .add_systems(
                PostUpdate,
                follow
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
struct GasUniform {
    into: Mat4,
    seed: Vec4,
    star: Vec4,
    thin: Vec4,
    thick: Vec4,
    lit: Vec4,
    globules: [Vec4; GLOBULES],
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
struct GasMaterial {
    #[uniform(0)]
    gas: GasUniform,
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    corners: Handle<Image>,
}

impl Material for GasMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/gas.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// How much of the star's light comes through the gas to the eye, from 0 to 1: behind a bank, the
/// visor has nothing to darken for.
#[derive(Resource)]
pub struct Clear(pub f32);

/// The gas drawn now: of which system.
#[derive(Component)]
struct Gas(usize, Banks);

/// The light of a nebula's thin parts and thick ones, how much it stops, and what its dust sends
/// back of the star's light.
fn light(glow: Glow) -> (Vec4, Vec3, Vec3) {
    match glow {
        // Oxygen shines teal where the gas is thin and hot, hydrogen red in the rest.
        Glow::Lit => (
            Vec4::new(0.05, 0.13, 0.16, 2.2),
            Vec3::new(0.52, 0.075, 0.1),
            Vec3::new(0.3, 0.2, 0.18),
        ),
        Glow::Mirror => (
            Vec4::new(0.03, 0.07, 0.17, 1.8),
            Vec3::new(0.12, 0.22, 0.46),
            Vec3::new(0.32, 0.46, 0.8),
        ),
        Glow::Amber => (
            Vec4::new(0.16, 0.08, 0.03, 2.4),
            Vec3::new(0.42, 0.22, 0.07),
            Vec3::new(0.8, 0.5, 0.24),
        ),
        Glow::Dark => (
            Vec4::new(0.025, 0.018, 0.013, 3.4),
            Vec3::new(0.035, 0.022, 0.014),
            Vec3::new(0.3, 0.2, 0.13),
        ),
    }
}

fn uniform(banks: &Banks, star: Vec3) -> GasUniform {
    let (thin, thick, lit) = light(banks.nebula().glow);
    GasUniform {
        into: Mat4::IDENTITY,
        seed: Vec3::from_array(banks.seed).extend(BILLOW),
        star: star.extend(REACH),
        thin,
        thick: thick.extend(0.0),
        lit: lit.extend(0.0),
        globules: (banks.globules).map(|(at, radius)| Vec3::from_array(at).extend(radius)),
    }
}

/// The corners of the gas's noise, as a texture that goes on without end.
fn corners() -> Image {
    let side = TILE as u32;
    let mut image = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: side,
        },
        TextureDimension::D3,
        lattice().to_vec(),
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// Hangs the gas on the place where ships arrive, while the system shown is a nebula's.
fn settle(
    mut commands: Commands,
    cosmos: Res<Cosmos>,
    frames: Res<Frames>,
    drawn: Query<(Entity, &Gas)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<GasMaterial>>,
) {
    let system = cosmos.shown;
    let mut there = false;
    for (entity, gas) in &drawn {
        if gas.0 == system {
            there = true;
        } else {
            commands.entity(entity).despawn();
        }
    }
    if there || frames.drawn != Some(system) || system < mmo_protocol::nav::first_nebula() {
        return;
    }
    let Some(beacon) = cosmos.nav.star_beacon(system) else {
        return;
    };
    let (Some(banks), Some(parent)) = (
        banks(&cosmos.nav, Frame::Beacon(beacon)),
        frames.beacons.get(&beacon),
    ) else {
        return;
    };
    // (Its star stays put about the place: at the frame's own way to it.)
    let (origin, turn) = cosmos.nav.frame_at(Frame::Beacon(beacon), 0.0);
    let way = -bevy::math::DVec3::from_array(origin).normalize_or_zero();
    let star = crate::space::dquat(turn).inverse() * way.as_vec3();
    let sphere = Sphere::new(REACH * 1.02)
        .mesh()
        .ico(5)
        .expect("fine")
        .with_inverted_winding()
        .expect("an indexed triangle list");
    commands.spawn((
        InGame,
        Gas(system, banks),
        Mesh3d(meshes.add(sphere)),
        MeshMaterial3d(materials.add(GasMaterial {
            gas: uniform(&banks, star),
            corners: images.add(corners()),
        })),
        Transform::default(),
        Visibility::default(),
        NoFrustumCulling,
        bevy::light::NotShadowCaster,
        ChildOf(*parent),
    ));
}

/// Each frame, the shader is told where the gas is in the scene, and how finely to draw it.
fn follow(
    graphics: Res<Graphics>,
    gas: Query<(&Gas, &GlobalTransform, &MeshMaterial3d<GasMaterial>)>,
    eye: Query<&GlobalTransform, With<MainCamera>>,
    mut materials: ResMut<Assets<GasMaterial>>,
    mut clear: ResMut<Clear>,
) {
    let (steps, fine) = graphics.gas_steps();
    clear.0 = 1.0;
    for (gas, at, material) in &gas {
        if let Some(mut material) = materials.get_mut(&material.0) {
            if let Ok(eye) = eye.single() {
                let from = at.affine().inverse().transform_point3(eye.translation());
                let way = material.gas.star.truncate();
                clear.0 = passing(&gas.1, from, way, material.gas.thin.w);
            }
            material.gas.into = Mat4::from(at.affine().inverse());
            material.gas.thick.w = steps as f32;
            material.gas.lit.w = f32::from(u8::from(fine));
        }
    }
}

/// How much light comes through the gas along a way, as the shader sums it.
fn passing(banks: &Banks, from: Vec3, way: Vec3, stops: f32) -> f32 {
    const STEPS: u16 = 32;
    let along = from.dot(way);
    let inside = along * along - from.length_squared() + REACH * REACH;
    if inside <= 0.0 {
        return 1.0;
    }
    let (first, last) = ((-along - inside.sqrt()).max(0.0), inside.sqrt() - along);
    let step = (last - first).max(0.0) / f32::from(STEPS);
    let depth: f32 = (0..STEPS)
        .map(|k| {
            let at = (from + way * (first + step * (f32::from(k) + 0.5))).to_array();
            (banks.veil(at) * stops + banks.globule(at) * 9.0) * step / BILLOW * 3.0
        })
        .sum();
    (-depth).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_globule_hides_the_star() {
        let banks = Banks::of(0);
        let (at, radius) = banks.globules[0];
        let at = Vec3::from_array(at);
        let way = at.normalize();
        assert!(passing(&banks, at - way * radius, way, 2.0) < 0.01);
        assert_eq!(passing(&banks, way * REACH * 1.5, way, 2.0), 1.0);
    }

    #[test]
    fn the_shader_is_the_protocols_gas() {
        // Its numbers are written twice: these are those of the sum.
        let shader = include_str!("gas.wgsl");
        for said in [
            "smoothstep(0.5, 0.78, n)",
            "smoothstep(0.02, 0.1, far)",
            "smoothstep(0.6, 1.0, far)",
            "noise(q * 0.7 + 11.0) * 1.4",
            "smoothstep(0.35, 1.0,",
        ] {
            assert!(shader.contains(said), "{said}");
        }
        assert!(shader.contains(&format!("+ 0.5) / {TILE}.0")));
        assert!(shader.contains(&format!("array<vec4<f32>, {GLOBULES}>")));
    }
}
