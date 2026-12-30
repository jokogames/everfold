//! The new Everlasting Encounter as the game draws it: free shapes ([`clay`]), its first place
//! ([`hall`]), what lights it, its people, its worlds turning. On trial beside the old station,
//! which it never touches ([`mmo_protocol::encounter`]): `--name Encounter` starts there.
//!
//! It is made only when the player is there, a piece at a time, so that nothing freezes: behind the
//! loading screen when they arrive there, in play otherwise. Its meshes are drawn with the voxels'
//! materials: no shader more.

pub mod clay;
pub mod hall;

use std::f32::consts::{PI, TAU};
use std::time::Duration;

use bevy::platform::time::Instant;
use bevy::prelude::*;
use mmo_protocol::deck::{Pose, Role};
use mmo_protocol::encounter::{self, AT, HEADING, LAMP_HEIGHT, LAMPS, POOL};
use mmo_protocol::nav::Frame;

use super::{Insides, Station, life};
use crate::lamps::Lamp;
use crate::player::{Footing, Player};
use crate::voxel::{Finish, MeshQueue, VoxelMaterials};
use hall::{ORRERY, PIECES, WORLDS};

/// The new station's place, all that is drawn of it under one entity.
#[derive(Resource, Default)]
pub struct Encounter {
    root: Option<Entity>,
    /// How many of its pieces are made.
    made: usize,
    triangles: usize,
    longest: Duration,
}

impl Encounter {
    /// Whether the player is there.
    pub fn here(&self) -> bool {
        self.root.is_some()
    }

    /// How many of its pieces are still to make.
    pub fn left(&self) -> usize {
        if self.here() {
            PIECES.len() - self.made
        } else {
            0
        }
    }
}

pub fn forget(mut encounter: ResMut<Encounter>) {
    *encounter = Encounter::default();
}

/// Something that turns about its own up, radians a second.
#[derive(Component)]
pub struct Turning(f32);

pub fn turn(time: Res<Time>, mut turning: Query<(&Turning, &mut Transform)>) {
    for (pace, mut at) in &mut turning {
        at.rotate_local_y(pace.0 * time.delta_secs());
    }
}

/// Made as the player comes, gone once they left; the old station's insides, far below, are not
/// drawn meanwhile.
#[allow(clippy::too_many_arguments)]
pub fn settle(
    mut commands: Commands,
    mut encounter: ResMut<Encounter>,
    loading: Option<Res<crate::loading::Loading>>,
    mut queue: ResMut<MeshQueue>,
    materials: Res<VoxelMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut skins: ResMut<Assets<StandardMaterial>>,
    players: Query<(&Transform, &Footing), With<Player>>,
    stations: Query<Entity, With<Station>>,
    mut insides: Query<&mut Visibility, With<Insides>>,
) {
    let (Ok((player, footing)), Ok(station)) = (players.single(), stations.single()) else {
        return;
    };
    let here = footing.frame == Frame::Station && encounter::within(player.translation.to_array());
    for mut seen in &mut insides {
        seen.set_if_neq(if here {
            Visibility::Hidden
        } else {
            Visibility::default()
        });
    }
    if !here {
        if let Some(root) = encounter.root {
            if let Ok(mut root) = commands.get_entity(root) {
                root.despawn();
            }
            *encounter = Encounter::default();
        }
        return;
    }
    let root = match encounter.root {
        Some(root) => root,
        None => {
            let root = commands
                .spawn((
                    Transform::from_translation(Vec3::from(AT)),
                    Visibility::default(),
                    ChildOf(station),
                ))
                .with_children(|hall| {
                    lights(hall);
                    people(hall, &mut meshes, &mut skins);
                    worlds(hall, &mut queue);
                })
                .id();
            encounter.root = Some(root);
            root
        }
    };
    if encounter.left() == 0 {
        return;
    }
    let (since, long) = (Instant::now(), crate::loading::a_piece(loading.is_some()));
    while encounter.left() > 0 && since.elapsed() < long {
        let begun = Instant::now();
        let (name, make) = PIECES[encounter.made];
        for (finish, clay) in make() {
            encounter.triangles += clay.triangles();
            let mesh = clay.build();
            // The floor keeps the Sun out: it is drawn with its shadow, at once.
            if name == "floor" && finish == Finish::Matte {
                let mut hull = commands.spawn((Mesh3d(meshes.add(mesh)), ChildOf(root)));
                materials.put_on(&mut hull, finish);
            } else {
                queue.show(root, finish, mesh);
            }
        }
        encounter.made += 1;
        encounter.longest = encounter.longest.max(begun.elapsed());
    }
    if encounter.left() == 0 {
        info!(
            "arrivals hall made: {} triangles, the longest piece in {:?}",
            encounter.triangles, encounter.longest
        );
    }
}

/// Few lamps, each lighting much: the corners are already darkened in the shapes' own colours.
fn lights(hall: &mut ChildSpawnerCommands) {
    let warm = Color::srgb(1.0, 0.8, 0.58);
    let night = Color::srgb(0.62, 0.76, 1.0);
    let mut lamp = |at: Vec3, color: Color, strength: f32, range: f32| {
        hall.spawn((
            Lamp::lit(strength),
            PointLight {
                color,
                intensity: 0.0,
                range,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(at),
        ));
    };
    // One lantern in two.
    for i in (0..LAMPS).step_by(2) {
        let [x, z] = encounter::lamp(i);
        lamp(Vec3::new(x, LAMP_HEIGHT, z), warm, 420_000.0, 26.0);
    }
    // Over the tree, and under its crown.
    lamp(Vec3::new(POOL[0], 16.5, POOL[1]), warm, 1_100_000.0, 40.0);
    // Over the landing.
    lamp(Vec3::new(0.0, 7.5, 25.0), warm, 420_000.0, 24.0);
    // The night's own, by the window.
    lamp(Vec3::new(-9.0, 13.0, -41.0), night, 520_000.0, 34.0);
    lamp(Vec3::new(9.0, 13.0, -41.0), night, 520_000.0, 34.0);
}

/// Who is there: by the pool, at the window, on the landing. Where (x, z), which way they look, and
/// what they do.
const PEOPLE: [([f32; 2], f32, Role, Pose); 13] = [
    ([3.4, 24.6], 2.4, Role::Steward, Pose::Standing),
    ([-6.4, 25.4], -1.2, Role::Explorer, Pose::Talking),
    ([-7.8, 25.0], 1.6, Role::Resident, Pose::Standing),
    ([11.8, -4.6], 0.4, Role::Scientist, Pose::Talking),
    ([12.9, -5.9], 2.6, Role::Explorer, Pose::Standing),
    ([-12.2, -13.6], -1.9, Role::Medic, Pose::Standing),
    ([-17.2, -2.0], 1.4, Role::Technician, Pose::Working),
    ([6.2, -40.6], 0.1, Role::Resident, Pose::Standing),
    ([7.4, -40.9], 0.5, Role::Resident, Pose::Talking),
    ([-5.0, -41.8], -0.1, Role::Explorer, Pose::Standing),
    ([-10.6, -39.0], -0.4, Role::Scientist, Pose::Standing),
    ([-3.6, 9.8], 0.3, Role::Technician, Pose::Talking),
    ([-4.6, 8.4], 3.5, Role::Scientist, Pose::Standing),
];

fn people(
    hall: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    skins: &mut Assets<StandardMaterial>,
) {
    let skin = skins.add(StandardMaterial {
        perceptual_roughness: 0.7,
        ..default()
    });
    for (i, ([x, z], looks, role, pose)) in PEOPLE.into_iter().enumerate() {
        let y = encounter::ground(x, z).unwrap_or(0.0);
        hall.spawn((
            Mesh3d(meshes.add(life::body(role, pose, i))),
            MeshMaterial3d(skin.clone()),
            Transform::from_xyz(x, y, z)
                .with_rotation(Quat::from_rotation_y(HEADING + looks))
                .with_scale(Vec3::splat(0.95 + (i * 5 % 11) as f32 * 0.01)),
            bevy::light::NotShadowCaster,
        ));
    }
}

/// The worlds round the tree, each on its own thread.
fn worlds(hall: &mut ChildSpawnerCommands, queue: &mut MeshQueue) {
    for (i, (.., pace)) in WORLDS.iter().enumerate() {
        // Hardly tilted, no two alike.
        let tilt = Quat::from_rotation_x(0.05 * (i as f32 * 2.1).sin())
            * Quat::from_rotation_z(0.06 * (i as f32 * 1.3).cos());
        let begins = Quat::from_rotation_y(i as f32 * 2.4 % TAU - PI);
        let world = hall
            .spawn((
                Turning(pace * TAU / 60.0),
                Transform::from_xyz(POOL[0], ORRERY, POOL[1]).with_rotation(tilt * begins),
                Visibility::default(),
            ))
            .id();
        for (finish, clay) in hall::world(i) {
            queue.show(world, finish, clay.build());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_stands_on_the_floor_out_of_the_way() {
        for ([x, z], ..) in PEOPLE {
            let floor = encounter::ground(x, z);
            assert!(floor.is_some_and(|y| y >= 0.0), "{x} {z}: {floor:?}");
            let p = [AT[0] + x, AT[1] + floor.unwrap(), AT[2] + z];
            assert!(!encounter::blocked(p, 0.3), "{x} {z}");
            // Nobody is in the middle of the way in.
            assert!(x.abs() > 2.0, "{x} {z}");
        }
    }
}
