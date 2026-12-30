//! The people's bodies as they move: sculpted parts ([`crate::human`]) hung from their joints, in
//! the classic science fiction of the station. Explorers of 2144 in fitted suits: a base colour
//! with white or gunmetal plates, a belt, gloves, boots, lit lines of their accent colour, a pack.
//! No two alike: the suit's colours, the skin, the hair (its cut and colour), the build come from a
//! seed (their name). Walking, running and jumping are animated by swinging the limbs, which bend
//! at the elbows and the knees.
//!
//! On their back, in a compact pack, they carry the Compas: the small building module that flies
//! out in build mode ([`crate::compas`]).
//!
//! The body faces -z; it stands on y = 0, about 1.8 m tall.

use bevy::prelude::*;

pub use crate::human::HIP;
use crate::human::{
    self, Body, CUTS, Colors, Cut, ELBOW, KNEE, LEG, NECK, Part as Piece, SHOULDER,
};

/// Where the Compas sits in its holder, from the hips.
pub const COMPAS_DOCK: Vec3 = Vec3::new(0.0, 0.47, 0.235);

/// The Compas in its holder on the body's back: hidden while it flies.
#[derive(Component)]
pub struct DockedCompas;

/// What turns about a joint. (The forearms hang from the arms, the shins from the legs.)
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Limb {
    Torso,
    Head,
    LeftArm,
    RightArm,
    LeftForearm,
    RightForearm,
    LeftLeg,
    RightLeg,
    LeftShin,
    RightShin,
}

/// How the body moves now: on the body's root, set by whatever moves it (the player's walk,
/// or what the server says of someone else), and read by [`animate`].
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub enum Gait {
    Idle,
    /// Walking or running, this many metres a second.
    Moving(f32),
    Jumping,
    /// Weightless, in the suit.
    Floating,
}

/// Whether someone is out in space in their suit, beside their [`Gait`], and how hard its
/// thrusters blow (0 to 1): [`wear`] shows it.
#[derive(Component, Clone, Copy, PartialEq, Debug, Default)]
pub struct Suited {
    pub on: bool,
    pub thrust: f32,
}

/// Something of the suit, on that body; seen only out in space. A thruster's flame, too.
#[derive(Component)]
pub struct Gear {
    root: Entity,
    flame: bool,
}

/// The suits are put on out in space, and taken off aboard; their flames follow the thrust.
pub fn wear(
    time: Res<Time>,
    bodies: Query<Ref<Suited>>,
    mut gear: Query<(Entity, &Gear, &mut Visibility, &mut Transform)>,
) {
    for (entity, part, mut seen, mut at) in &mut gear {
        let Ok(suited) = bodies.get(part.root) else {
            continue;
        };
        // (Inherited: one's own body is out of sight in first person.)
        let on = suited.on && (!part.flame || suited.thrust > 0.04);
        seen.set_if_neq(if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if on && part.flame {
            let flicker =
                0.88 + 0.12 * (time.elapsed_secs() * 47.0 + entity.index_u32() as f32).sin();
            let long = (0.25 + 0.75 * suited.thrust) * flicker;
            at.scale = Vec3::new(0.7 + 0.3 * suited.thrust, long, 0.7 + 0.3 * suited.thrust);
        }
    }
}

/// The suits' base colours, sRGB.
const SUITS: [[f32; 3]; 8] = [
    [0.85, 0.86, 0.88],
    [0.2, 0.21, 0.24],
    [0.1, 0.15, 0.32],
    [0.3, 0.33, 0.24],
    [0.62, 0.54, 0.42],
    [0.42, 0.1, 0.13],
    [0.08, 0.28, 0.32],
    [0.42, 0.44, 0.48],
];
/// Their accents, lit: cyan, magenta, amber, green, white.
const ACCENTS: [[f32; 3]; 5] = [
    [0.2, 2.6, 3.6],
    [3.0, 0.3, 2.4],
    [3.4, 1.5, 0.2],
    [0.4, 3.0, 0.9],
    [2.6, 2.8, 3.0],
];
/// Skins, from fair to dark.
pub const SKINS: [[f32; 3]; 6] = [
    [0.91, 0.73, 0.63],
    [0.84, 0.63, 0.5],
    [0.72, 0.51, 0.38],
    [0.58, 0.39, 0.27],
    [0.43, 0.28, 0.19],
    [0.3, 0.19, 0.13],
];
pub const HAIRS: [[f32; 3]; 7] = [
    [0.07, 0.06, 0.055],
    [0.2, 0.13, 0.08],
    [0.36, 0.22, 0.11],
    [0.7, 0.54, 0.32],
    [0.5, 0.2, 0.1],
    [0.7, 0.7, 0.71],
    [0.14, 0.35, 0.55],
];

/// Who someone looks like, from their seed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    suit: [f32; 3],
    /// Its plates: white, or gunmetal on a white suit.
    plates: [f32; 3],
    accent: [f32; 3],
    skin: [f32; 3],
    hair: [f32; 3],
    cut: Cut,
    build: u8,
    /// Broader or slimmer, taller or shorter.
    broad: f32,
    tall: f32,
}

impl Style {
    pub fn of(seed: u64) -> Self {
        let pick =
            |slot: u64, n: usize| (mix(seed ^ slot.wrapping_mul(0x9E37_79B9)) % n as u64) as usize;
        let unit = |slot: u64| (mix(seed.rotate_left(17) ^ slot) % 10_000) as f32 / 10_000.0;
        let suit = SUITS[pick(1, SUITS.len())];
        let light = suit.iter().sum::<f32>() > 2.0;
        Style {
            suit,
            plates: if light {
                [0.27, 0.29, 0.33]
            } else {
                [0.88, 0.89, 0.91]
            },
            accent: ACCENTS[pick(2, ACCENTS.len())],
            skin: SKINS[pick(3, SKINS.len())],
            hair: HAIRS[pick(4, HAIRS.len())],
            cut: CUTS[pick(5, CUTS.len())],
            build: pick(8, 2) as u8,
            broad: 0.95 + unit(6) * 0.1,
            tall: 0.96 + unit(7) * 0.07,
        }
    }

    /// From a name, the same for everyone who sees it.
    pub fn of_name(name: &str) -> Self {
        Self::of(name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        }))
    }

    /// Their head and shoulders, from the hips, for a portrait.
    pub fn bust(&self) -> Body {
        let mut bust = Body::default();
        let (build, cut, colors) = (self.build, self.cut, self.colors());
        let torso = Piece::Torso { build, coat: false };
        // (As finely made as their body, which is made anyway.)
        bust.part(torso, true, Transform::IDENTITY, &colors);
        let neck = Transform::from_translation(Vec3::Y * NECK);
        bust.part(Piece::Head { build, cut }, true, neck, &colors);
        bust
    }

    /// The light of their suit, linear, no more than one.
    pub fn glow(&self) -> Vec3 {
        let glow = Vec3::from(self.accent);
        glow / glow.max_element().max(1e-3)
    }

    fn colors(&self) -> Colors {
        colors(
            self.suit,
            self.plates,
            self.skin,
            self.hair,
            [0.13, 0.135, 0.15],
        )
    }
}

/// Someone's colours (sRGB), as [`crate::human::Of`] orders them.
pub fn colors(
    suit: [f32; 3],
    plates: [f32; 3],
    skin: [f32; 3],
    hair: [f32; 3],
    glove: [f32; 3],
) -> Colors {
    let lips = [skin[0] * 0.86, skin[1] * 0.64, skin[2] * 0.66];
    [
        suit,
        plates,
        [0.12, 0.125, 0.14],
        [0.8, 0.81, 0.83],
        [0.55, 0.57, 0.61],
        skin,
        lips,
        hair,
        glove,
    ]
    .map(|c| {
        let c = Color::srgb(c[0], c[1], c[2]).to_linear();
        [c.red, c.green, c.blue]
    })
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// What the small hard things on a body are made of (the rest is one mesh, its colours in it).
struct Look {
    metal: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    white: Handle<StandardMaterial>,
    accent: Handle<StandardMaterial>,
    /// The suit's: its visor, and its thrusters' flames.
    visor: Handle<StandardMaterial>,
    flame: Handle<StandardMaterial>,
}

impl Look {
    fn new(materials: &mut Assets<StandardMaterial>, style: &Style) -> Self {
        let mut m = |c: [f32; 3], rough: f32, metal: f32| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                perceptual_roughness: rough,
                metallic: metal,
                ..default()
            })
        };
        let a = style.accent;
        Self {
            metal: m([0.5, 0.52, 0.56], 0.3, 0.85),
            dark: m([0.12, 0.125, 0.14], 0.5, 0.2),
            white: m([0.92, 0.93, 0.95], 0.4, 0.0),
            accent: materials.add(StandardMaterial {
                base_color: Color::BLACK,
                emissive: LinearRgba::rgb(a[0], a[1], a[2]),
                ..default()
            }),
            // Gilded, as visors are against the Sun; one makes the face out behind it.
            visor: materials.add(StandardMaterial {
                base_color: Color::srgba(0.42, 0.27, 0.09, 0.62),
                perceptual_roughness: 0.06,
                metallic: 0.75,
                reflectance: 0.9,
                alpha_mode: AlphaMode::Blend,
                ..default()
            }),
            flame: materials.add(StandardMaterial {
                base_color: Color::linear_rgba(1.6, 2.2, 4.2, 0.55),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                ..default()
            }),
        }
    }
}

/// Something hard on a limb: its mesh, its material, where it sits about the joint.
type Thing = (Handle<Mesh>, Handle<StandardMaterial>, Transform);

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

/// The pack on the back, its lights, the cradle of the Compas; the light on the breast.
fn on_torso(meshes: &mut Assets<Mesh>, l: &Look) -> Vec<Thing> {
    let mut things = vec![
        (
            meshes.add(Capsule3d::new(0.085, 0.13)),
            l.dark.clone(),
            at(0.0, 0.36, 0.145).with_scale(Vec3::new(1.35, 1.0, 0.62)),
        ),
        (
            meshes.add(Torus::new(0.066, 0.082)),
            l.metal.clone(),
            at(COMPAS_DOCK.x, COMPAS_DOCK.y - 0.05, COMPAS_DOCK.z - 0.01),
        ),
        (
            meshes.add(Capsule3d::new(0.0055, 0.05)),
            l.accent.clone(),
            at(0.062, 0.45, -0.128).with_rotation(Quat::from_rotation_z(1.2)),
        ),
    ];
    for x in [-0.085, 0.085] {
        things.push((
            meshes.add(Capsule3d::new(0.007, 0.1)),
            l.accent.clone(),
            at(x, 0.36, 0.19),
        ));
    }
    things
}

/// An ear piece, lit.
fn on_head(meshes: &mut Assets<Mesh>, l: &Look) -> Vec<Thing> {
    vec![
        (
            meshes.add(Sphere::new(0.016)),
            l.metal.clone(),
            at(0.088, 0.172, 0.012).with_scale(Vec3::new(0.5, 1.0, 1.0)),
        ),
        (
            meshes.add(Sphere::new(0.007)),
            l.accent.clone(),
            at(0.095, 0.172, 0.012),
        ),
    ]
}

/// The suit's helmet, about the neck's joint: a shell open on a gilded visor, a lit line round it,
/// a collar, a lamp on each side.
fn helmet(meshes: &mut Assets<Mesh>, l: &Look) -> Vec<Thing> {
    let forward = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let mut things = vec![
        (
            meshes.add(Sphere::new(0.172)),
            l.white.clone(),
            at(0.0, 0.185, 0.048).with_scale(Vec3::new(0.97, 1.04, 0.94)),
        ),
        (
            meshes.add(Sphere::new(0.163)),
            l.visor.clone(),
            at(0.0, 0.185, -0.014).with_scale(Vec3::new(0.96, 1.02, 1.0)),
        ),
        (
            meshes.add(Torus::new(0.15, 0.164)),
            l.accent.clone(),
            at(0.0, 0.185, -0.004)
                .with_rotation(forward)
                .with_scale(Vec3::new(0.99, 1.0, 1.05)),
        ),
        (
            meshes.add(Torus::new(0.092, 0.134)),
            l.metal.clone(),
            at(0.0, 0.035, 0.012),
        ),
    ];
    for x in [-1.0f32, 1.0] {
        things.push((
            meshes.add(Capsule3d::new(0.022, 0.05)),
            l.dark.clone(),
            at(x * 0.165, 0.215, 0.03).with_rotation(forward),
        ));
        things.push((
            meshes.add(Sphere::new(0.017)),
            l.accent.clone(),
            at(x * 0.165, 0.215, -0.022),
        ));
    }
    things
}

/// The suit's pack, about the hips: a tank with its thruster on each side of the Compas, a yoke
/// over the shoulders, a lit plate on the breast. And the flames.
fn thrusters(meshes: &mut Assets<Mesh>, l: &Look) -> (Vec<Thing>, Vec<Thing>) {
    let mut things = vec![
        (
            meshes.add(Capsule3d::new(0.03, 0.27)),
            l.dark.clone(),
            at(0.0, 0.2, 0.19).with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
        ),
        (
            meshes.add(Capsule3d::new(0.045, 0.07)),
            l.white.clone(),
            at(0.0, 0.37, -0.118)
                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::new(1.0, 1.0, 0.5)),
        ),
        (
            meshes.add(Capsule3d::new(0.008, 0.075)),
            l.accent.clone(),
            at(0.0, 0.37, -0.142).with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
        ),
    ];
    let mut flames = Vec::new();
    for x in [-1.0f32, 1.0] {
        // (Splayed a little: the flames go clear of the legs.)
        let turn = Quat::from_rotation_z(x * 0.16) * Quat::from_rotation_x(-0.2);
        let tank = Vec3::new(x * 0.165, 0.34, 0.2);
        let mut put = |mesh: Handle<Mesh>, look: &Handle<StandardMaterial>, y: f32| {
            things.push((
                mesh,
                look.clone(),
                Transform::from_translation(tank + turn * (Vec3::Y * y)).with_rotation(turn),
            ));
        };
        put(meshes.add(Capsule3d::new(0.068, 0.22)), &l.white, 0.0);
        put(meshes.add(Torus::new(0.06, 0.078)), &l.dark, 0.06);
        put(meshes.add(Torus::new(0.062, 0.073)), &l.accent, -0.07);
        put(
            meshes.add(ConicalFrustum {
                radius_top: 0.032,
                radius_bottom: 0.055,
                height: 0.07,
            }),
            &l.metal,
            -0.2,
        );
        // Hung by its top, so that it grows downward; point down.
        flames.push((
            meshes.add(
                Cone::new(0.042, 0.5)
                    .mesh()
                    .build()
                    .rotated_by(Quat::from_rotation_x(std::f32::consts::PI))
                    .translated_by(Vec3::NEG_Y * 0.25),
            ),
            l.flame.clone(),
            Transform::from_translation(tank + turn * (Vec3::NEG_Y * 0.23)).with_rotation(turn),
        ));
        // A pad over each shoulder.
        things.push((
            meshes.add(Capsule3d::new(0.055, 0.06)),
            l.white.clone(),
            at(x * 0.17, 0.5, 0.03)
                .with_rotation(Quat::from_rotation_z(x * -0.9))
                .with_scale(Vec3::new(0.7, 1.0, 1.25)),
        ));
    }
    (things, flames)
}

/// A lit line on the outer side of a limb.
fn line(meshes: &mut Assets<Mesh>, l: &Look, x: f32, y: f32, long: f32) -> Thing {
    (
        meshes.add(Capsule3d::new(0.0055, long)),
        l.accent.clone(),
        at(x, y, 0.0),
    )
}

/// The Compas: a white sphere, a band of gunmetal round it, a lit eye, two small fins.
fn compas(meshes: &mut Assets<Mesh>, l: &Look) -> Vec<Thing> {
    let mut things = vec![
        (
            meshes.add(Sphere::new(0.07)),
            l.white.clone(),
            Transform::IDENTITY,
        ),
        (
            meshes.add(Torus::new(0.065, 0.08)),
            l.metal.clone(),
            Transform::IDENTITY,
        ),
        (
            meshes.add(Sphere::new(0.026)),
            l.accent.clone(),
            at(0.0, 0.0, 0.06),
        ),
    ];
    for x in [-1.0f32, 1.0] {
        things.push((
            meshes.add(Sphere::new(0.04)),
            l.dark.clone(),
            at(x * 0.08, 0.01, 0.0).with_scale(Vec3::new(0.45, 0.25, 1.1)),
        ));
    }
    things
}

/// A joint of a body, and the body's root (the entity `spawn_avatar` was given), which holds its
/// [`Gait`] and [`Stride`].
#[derive(Component)]
pub struct Part(Entity);

impl Part {
    /// Whether it is of that body.
    pub fn of(&self, root: Entity) -> bool {
        self.0 == root
    }
}

/// Where a body is in its stride.
#[derive(Component, Default)]
pub struct Stride(f32);

/// A limb to spawn: its joint, what it is sculpted of, what is on it, and what hangs from it.
struct Hung {
    limb: Limb,
    joint: Vec3,
    sculpted: Vec<Piece>,
    things: Vec<Thing>,
    /// What the suit adds to it, and its flames.
    gear: (Vec<Thing>, Vec<Thing>),
    then: Option<Box<Hung>>,
}

fn limbs(meshes: &mut Assets<Mesh>, look: &Look, style: &Style) -> Vec<Hung> {
    let build = style.build;
    let wide = if build == 1 { 0.93 } else { 1.0 };
    let mut all = vec![
        Hung {
            limb: Limb::Torso,
            joint: Vec3::Y * HIP,
            sculpted: vec![Piece::Torso { build, coat: false }],
            things: on_torso(meshes, look),
            gear: thrusters(meshes, look),
            then: None,
        },
        Hung {
            limb: Limb::Head,
            joint: Vec3::Y * (HIP + NECK),
            sculpted: vec![Piece::Head {
                build,
                cut: style.cut,
            }],
            things: on_head(meshes, look),
            gear: (helmet(meshes, look), Vec::new()),
            then: None,
        },
    ];
    for right in [false, true] {
        let x = if right { 1.0 } else { -1.0 };
        let pick = |left: Limb, other: Limb| if right { other } else { left };
        all.push(Hung {
            limb: pick(Limb::LeftArm, Limb::RightArm),
            joint: Vec3::Y * HIP + SHOULDER * Vec3::new(x * wide, 1.0, 1.0),
            sculpted: vec![Piece::UpperArm(right)],
            things: Vec::new(),
            gear: Default::default(),
            then: Some(Box::new(Hung {
                limb: pick(Limb::LeftForearm, Limb::RightForearm),
                joint: Vec3::Y * ELBOW,
                sculpted: vec![Piece::Forearm(right), Piece::Hand(right)],
                things: vec![line(meshes, look, x * 0.047, -0.135, 0.06)],
                gear: Default::default(),
                then: None,
            })),
        });
        all.push(Hung {
            limb: pick(Limb::LeftLeg, Limb::RightLeg),
            joint: Vec3::new(x * LEG, HIP, 0.0),
            sculpted: vec![Piece::Thigh(right)],
            things: vec![line(meshes, look, x * 0.081, -0.11, 0.09)],
            gear: Default::default(),
            then: Some(Box::new(Hung {
                limb: pick(Limb::LeftShin, Limb::RightShin),
                joint: Vec3::Y * KNEE,
                sculpted: vec![Piece::Shin(right)],
                things: Vec::new(),
                gear: Default::default(),
                then: None,
            })),
        });
    }
    all
}

/// The body, spawned under `parent` (which should carry a [`Gait`] and a [`Stride`]), its joints
/// tagged with their [`Limb`]. `own`: the player's own body, whose Compas flies out in build mode
/// (another's stays in its holder).
pub fn spawn_avatar(
    parent: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    own: bool,
    style: Style,
) {
    let root = parent.target_entity();
    let look = Look::new(materials, &style);
    let body = materials.add(StandardMaterial {
        perceptual_roughness: 0.62,
        reflectance: 0.35,
        ..default()
    });
    let colors = style.colors();
    let limbs = limbs(meshes, &look, &style);
    let mut module = Some(compas(meshes, &look));
    let size = Vec3::new(style.broad, style.tall, style.broad);
    for hung in limbs {
        spawn_limb(
            parent,
            meshes,
            &body,
            &colors,
            root,
            hung,
            size,
            &mut module,
            own,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_limb(
    parent: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    body: &Handle<StandardMaterial>,
    colors: &Colors,
    root: Entity,
    hung: Hung,
    size: Vec3,
    module: &mut Option<Vec<Thing>>,
    own: bool,
) {
    let mut whole = Body::default();
    for piece in hung.sculpted {
        whole.part(piece, true, Transform::IDENTITY, colors);
    }
    let joint = hung.joint * size;
    let limb = hung.limb;
    parent
        .spawn((
            limb,
            Part(root),
            Rest(joint),
            Transform::from_translation(joint).with_scale(size),
            Visibility::default(),
            Mesh3d(meshes.add(whole.mesh())),
            MeshMaterial3d(body.clone()),
        ))
        .with_children(|p| {
            for (mesh, material, transform) in hung.things {
                p.spawn((Mesh3d(mesh), MeshMaterial3d(material), transform));
            }
            let (worn, flames) = hung.gear;
            let worn = worn.into_iter().map(|thing| (thing, false));
            for ((mesh, material, transform), flame) in
                worn.chain(flames.into_iter().map(|thing| (thing, true)))
            {
                p.spawn((
                    Gear { root, flame },
                    Mesh3d(mesh),
                    MeshMaterial3d(material),
                    transform,
                    Visibility::Hidden,
                ));
            }
            // (What hangs from a limb is sized with it already.)
            if let Some(then) = hung.then {
                spawn_limb(p, meshes, body, colors, root, *then, Vec3::ONE, module, own);
            }
            if limb == Limb::Torso
                && let Some(module) = module.take()
            {
                // Its eye looks back, out of the holder.
                let mut holder = p.spawn((
                    Transform::from_translation(COMPAS_DOCK),
                    Visibility::default(),
                ));
                if own {
                    holder.insert(DockedCompas);
                }
                holder.with_children(|c| {
                    for (mesh, material, transform) in module {
                        c.spawn((Mesh3d(mesh), MeshMaterial3d(material), transform));
                    }
                });
            }
        });
}

/// One's own arms, as one sees them in first person: apart from the body, which is not drawn then,
/// and hung from the view.
#[derive(Component)]
pub struct OwnArms;

/// The two arms, under an entity that is given an [`OwnArms`].
pub fn spawn_arms(
    parent: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    style: Style,
) {
    let root = parent.target_entity();
    let look = Look::new(materials, &style);
    let skin = materials.add(StandardMaterial {
        perceptual_roughness: 0.62,
        reflectance: 0.35,
        ..default()
    });
    let colors = style.colors();
    let arms = limbs(meshes, &look, &style)
        .into_iter()
        .filter(|hung| matches!(hung.limb, Limb::LeftArm | Limb::RightArm));
    for hung in arms {
        let mut none = None;
        spawn_limb(
            parent,
            meshes,
            &skin,
            &colors,
            root,
            hung,
            Vec3::ONE,
            &mut none,
            true,
        );
    }
}

/// How one's own arms are held: where in the stride, how wide it swings (0 to 1), from walking (0)
/// to running (1), how far up they go in a leap or a fall (0 to 1), and the breath (−1 to 1).
#[derive(Clone, Copy, Debug, Default)]
pub struct Swing {
    pub phase: f32,
    pub wide: f32,
    pub run: f32,
    pub air: f32,
    pub breath: f32,
}

impl Swing {
    /// Where a joint of an arm is about the eyes, x to the right and -z ahead.
    pub fn place(&self, limb: Limb) -> Option<Transform> {
        let (right, upper) = match limb {
            Limb::LeftArm => (false, true),
            Limb::RightArm => (true, true),
            Limb::LeftForearm => (false, false),
            Limb::RightForearm => (true, false),
            _ => return None,
        };
        let side = if right { 1.0 } else { -1.0 };
        // One forward while the other goes back.
        let swing = self.phase.sin() * side * self.wide;
        let forward = swing.max(0.0);
        if !upper {
            let bend = 1.2 + 0.1 * self.run + 0.12 * forward - 0.2 * self.air;
            return Some(Transform::from_xyz(0.0, ELBOW, 0.0).with_rotation(
                // (Turned in a little: the hands come toward the middle.)
                Quat::from_rotation_y(side * 0.22) * Quat::from_rotation_x(bend),
            ));
        }
        let lift = 0.52 + swing * (0.3 + 0.15 * self.run) + 0.35 * self.air + self.breath * 0.012;
        let at = Vec3::new(
            side * (0.25 + 0.05 * self.air),
            -0.2 + self.breath * 0.004 + 0.03 * self.run
                - (self.phase.cos().abs()) * 0.02 * self.wide,
            0.06 - swing * 0.07,
        );
        Some(Transform::from_translation(at).with_rotation(
            Quat::from_rotation_z(side * (0.1 + 0.25 * self.air)) * Quat::from_rotation_x(lift),
        ))
    }
}

/// What a hand is closed on: where, and which way its thumb points along it, from the eyes; and about
/// where the elbow is.
#[derive(Clone, Copy, Debug)]
pub struct Grip {
    pub at: Vec3,
    pub thumb: Vec3,
    pub elbow: Vec3,
}

impl Grip {
    /// Where a joint of the arm that holds it is about the eyes, as [`Swing::place`] gives it.
    pub fn place(&self, right: bool, upper: bool) -> Transform {
        /// From the elbow to the palm.
        const PALM: f32 = 0.3;
        let side = if right { 1.0 } else { -1.0 };
        // Down the forearm (-y), the thumb's side (-z): what is held lies across the palm.
        let along = (self.at - self.elbow).normalize_or(Vec3::NEG_Z);
        let y = -along;
        let z = (-self.thumb)
            .reject_from(y)
            .normalize_or(y.any_orthonormal_vector());
        let forearm = Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z));
        let palm = self.at + forearm * Vec3::X * side * 0.03;
        let elbow = palm - along * PALM;
        let shoulder = Vec3::new(side * 0.27, elbow.y.min(-0.4) - 0.05, 0.12);
        let arm = Quat::from_rotation_arc(Vec3::NEG_Y, (elbow - shoulder).normalize_or(along));
        if upper {
            Transform::from_translation(elbow - arm * (Vec3::Y * ELBOW)).with_rotation(arm)
        } else {
            Transform::from_xyz(0.0, ELBOW, 0.0).with_rotation(arm.inverse() * forearm)
        }
    }
}

/// On a body whose hands hold a tool before its chest: its arms do not swing.
#[derive(Component)]
pub struct Holds;

/// Where a joint sits when the body stands still.
#[derive(Component)]
pub struct Rest(Vec3);

/// Every body's limbs, swung by its gait: a stride's phase runs with the distance covered.
pub fn animate(
    time: Res<Time>,
    mut bodies: Query<(Entity, &Gait, &mut Stride, Has<Holds>)>,
    mut limbs: Query<(&Part, &Limb, &Rest, &mut Transform)>,
) {
    let poses: std::collections::HashMap<Entity, Pose> = bodies
        .iter_mut()
        .map(|(entity, gait, mut stride, holds)| {
            let mut pose = Pose::of(&time, *gait, &mut stride.0);
            pose.holds = holds;
            (entity, pose)
        })
        .collect();
    for (part, limb, rest, mut transform) in &mut limbs {
        if let Some(pose) = poses.get(&part.0) {
            pose.place(*limb, rest, &mut transform);
        }
    }
}

/// How a body is held this frame.
struct Pose {
    /// Its breath, a slow swing between -1 and 1.
    breath: f32,
    /// Where it is in its stride, and how wide it is.
    phase: f32,
    wide: f32,
    /// From walking (0) to running (1).
    run: f32,
    jumping: bool,
    /// Weightless: since when, for its slow sway.
    floating: Option<f32>,
    /// A tool, in both hands.
    holds: bool,
}

impl Pose {
    fn of(time: &Time, gait: Gait, phase: &mut f32) -> Self {
        let (wide, run) = match gait {
            Gait::Moving(speed) => {
                // A stride of about 1.4 m walking, longer running.
                *phase += time.delta_secs() * speed / (0.7 + speed * 0.06) * std::f32::consts::PI;
                (
                    (0.3 + speed * 0.07).min(0.85),
                    ((speed - 3.0) / 5.0).clamp(0.0, 1.0),
                )
            }
            _ => {
                *phase = 0.0;
                (0.0, 0.0)
            }
        };
        Self {
            breath: (time.elapsed_secs() * 1.6).sin(),
            phase: *phase,
            wide,
            run,
            jumping: gait == Gait::Jumping,
            floating: (gait == Gait::Floating).then(|| time.elapsed_secs()),
            holds: false,
        }
    }

    /// A joint of who floats: arms and legs a little apart, bent, swaying each in its time.
    fn afloat(t: f32, limb: Limb, rest: &Rest, transform: &mut Transform) {
        let sway = |pace: f32, phase: f32| (t * pace + phase).sin();
        let (x, z) = match limb {
            Limb::Torso => (-0.05 + 0.02 * sway(0.7, 0.0), 0.0),
            Limb::Head => (0.04 + 0.03 * sway(0.5, 1.0), 0.0),
            Limb::LeftArm => (0.35 + 0.08 * sway(0.8, 0.4), -0.5 + 0.06 * sway(0.6, 2.0)),
            Limb::RightArm => (0.45 + 0.08 * sway(0.7, 2.4), 0.5 + 0.06 * sway(0.65, 0.3)),
            Limb::LeftForearm => (0.75 + 0.1 * sway(0.9, 1.1), 0.0),
            Limb::RightForearm => (0.6 + 0.1 * sway(0.8, 3.0), 0.0),
            Limb::LeftLeg => (0.3 + 0.07 * sway(0.6, 0.9), -0.1),
            Limb::RightLeg => (0.05 + 0.07 * sway(0.55, 2.7), 0.1),
            Limb::LeftShin => (-0.75 + 0.1 * sway(0.7, 1.9), 0.0),
            Limb::RightShin => (-0.4 + 0.1 * sway(0.65, 0.2), 0.0),
        };
        transform.rotation = Quat::from_rotation_z(z) * Quat::from_rotation_x(x);
        let shin = matches!(limb, Limb::LeftShin | Limb::RightShin);
        if !shin && !matches!(limb, Limb::LeftForearm | Limb::RightForearm) {
            transform.translation = rest.0;
        }
    }

    fn place(&self, limb: Limb, rest: &Rest, transform: &mut Transform) {
        let Self {
            breath,
            phase,
            wide,
            run,
            jumping,
            floating,
            holds,
        } = *self;
        if let Some(t) = floating {
            return Self::afloat(t, limb, rest, transform);
        }
        let lean = 0.2 * run;
        let (swing, onward) = (phase.sin() * wide, phase.cos());
        // A knee bends while its leg comes forward, an elbow more as one runs.
        let knee = |onward: f32| -(0.1 * wide + onward.max(0.0) * wide * (1.0 + 0.7 * run));
        let elbow = |swing: f32| 0.16 + 0.25 * wide + 1.1 * run + swing.max(0.0) * 0.4;
        let angle = match (limb, jumping) {
            (Limb::LeftArm, _) if holds => 0.75 - lean,
            (Limb::RightArm, _) if holds => 0.6 - lean,
            (Limb::LeftForearm | Limb::RightForearm, _) if holds => 0.95,

            (Limb::LeftLeg, false) => swing + 0.12 * run,
            (Limb::RightLeg, false) => -swing + 0.12 * run,
            (Limb::LeftShin, false) => knee(onward),
            (Limb::RightShin, false) => knee(-onward),
            (Limb::LeftArm, false) => -swing * 0.75 - lean + breath * 0.02,
            (Limb::RightArm, false) => swing * 0.75 - lean - breath * 0.02,
            (Limb::LeftForearm, false) => elbow(-swing),
            (Limb::RightForearm, false) => elbow(swing),
            (Limb::LeftLeg, true) => 0.75,
            (Limb::RightLeg, true) => 0.1,
            (Limb::LeftShin, true) => -1.1,
            (Limb::RightShin, true) => -0.55,
            (Limb::LeftArm | Limb::RightArm, true) => 0.55,
            (Limb::LeftForearm | Limb::RightForearm, true) => 0.9,
            (Limb::Torso, _) => -lean,
            // It looks ahead all the same.
            (Limb::Head, _) => -lean * 0.3 + breath * 0.01,
        };
        let aside = match limb {
            // (Both hands toward the middle.)
            Limb::LeftArm if holds => 0.3,
            Limb::RightArm if holds => -0.12,

            Limb::LeftArm => -0.09 - if jumping { 0.5 } else { 0.0 },
            Limb::RightArm => 0.09 + if jumping { 0.5 } else { 0.0 },
            _ => 0.0,
        };
        // The shoulders turn against the hips.
        let twist = match limb {
            Limb::Torso => swing * 0.12,
            _ => 0.0,
        };
        transform.rotation = Quat::from_rotation_y(twist)
            * Quat::from_rotation_z(aside)
            * Quat::from_rotation_x(angle);
        if matches!(
            limb,
            Limb::LeftForearm | Limb::RightForearm | Limb::LeftShin | Limb::RightShin
        ) {
            return;
        }
        // The upper body leans forward from the hips: what hangs from it moves with it.
        let hip = Vec3::new(0.0, HIP, 0.0);
        let upper = matches!(limb, Limb::Head | Limb::LeftArm | Limb::RightArm);
        let at = if upper {
            hip + Quat::from_rotation_y(swing * 0.12)
                * Quat::from_rotation_x(-lean)
                * (rest.0 - hip)
        } else {
            rest.0
        };
        // Lower as the legs are apart, and breathing.
        let bob = -(1.0 - (swing * 0.8).cos()) * 0.35 + phase.cos().abs() * 0.05 * run;
        let breathing = if upper { breath * 0.003 } else { 0.0 };
        transform.translation = at + Vec3::Y * (bob + breathing);
    }
}

/// Someone standing still in a pose, all in one mesh: for those who stay where they are.
pub fn posed(
    colors: &Colors,
    (build, cut, coat): (u8, Cut, bool),
    hip: f32,
    legs: (f32, f32),
    arms: [(f32, f32); 2],
) -> Mesh {
    let mut whole = Body::default();
    let turned = |at: Vec3, x: f32, z: f32| {
        Transform::from_translation(at)
            .with_rotation(Quat::from_rotation_z(z) * Quat::from_rotation_x(x))
    };
    let mut put = |piece, at| whole.part(piece, false, at, colors);
    put(
        Piece::Torso { build, coat },
        turned(Vec3::Y * hip, 0.0, 0.0),
    );
    put(
        Piece::Head { build, cut },
        turned(Vec3::Y * (hip + human::NECK), 0.0, 0.0),
    );
    let wide = if build == 1 { 0.93 } else { 1.0 };
    for (k, right) in [false, true].into_iter().enumerate() {
        let x = if right { 1.0 } else { -1.0 };
        let leg = turned(Vec3::new(x * LEG, hip, 0.0), legs.0, 0.0);
        put(Piece::Thigh(right), leg);
        put(
            Piece::Shin(right),
            leg * turned(Vec3::Y * KNEE, legs.1, 0.0),
        );
        let shoulder = Vec3::Y * hip + SHOULDER * Vec3::new(x * wide, 1.0, 1.0);
        let arm = turned(shoulder, arms[k].0, x * 0.09);
        put(Piece::UpperArm(right), arm);
        let forearm = arm * turned(Vec3::Y * ELBOW, arms[k].1, 0.0);
        put(Piece::Forearm(right), forearm);
        put(Piece::Hand(right), forearm);
    }
    whole.mesh()
}
