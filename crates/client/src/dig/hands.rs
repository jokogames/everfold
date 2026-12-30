//! The others digging: the tool in their hands and its beam, as long as their strokes come. All of it
//! follows from what everyone is told of a stroke (whose, where, with what).

use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmo_protocol::dig::{Stroke, Tool};

use super::Digs;
use super::tool::{Bits, LASER_AT, swung};
use crate::Screen;
use crate::avatar::{Gait, Holds};
use crate::others::Other;
use crate::ship::Ship;

pub struct HandsPlugin;

impl Plugin for HandsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Given>()
            .init_resource::<Diggers>()
            .add_systems(OnExit(Screen::Playing), forget)
            .add_systems(
                Update,
                (dig, hold)
                    .chain()
                    .after(super::tool::dust)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// Strokes just given: where, in the site's frame, and by whom.
#[derive(Resource, Default)]
pub struct Given(pub Vec<(Vec3, Stroke, u64)>);

/// Who digs, by their presence.
#[derive(Resource, Default)]
struct Diggers(HashMap<u64, Digger>);

struct Digger {
    tool: Tool,
    at: Vec3,
    since: f32,
    /// What is drawn of it, children of the ground's root: the tool, the beam.
    drawn: Vec<Entity>,
}

/// How long after a stroke the tool is still in hand, and the beam lit, seconds.
const HELD: f32 = 2.5;
const LIT: f32 = 0.45;

fn forget(mut given: ResMut<Given>, mut diggers: ResMut<Diggers>) {
    given.0.clear();
    diggers.0.clear();
}

#[allow(clippy::too_many_arguments)]
fn dig(
    mut commands: Commands,
    time: Res<Time>,
    bits: Res<Bits>,
    digs: Res<Digs>,
    mut given: ResMut<Given>,
    mut diggers: ResMut<Diggers>,
    others: Query<(&Other, &GlobalTransform)>,
    ships: Query<(&Ship, &GlobalTransform)>,
    roots: Query<&GlobalTransform>,
    mut drawn: Query<(&mut Transform, &mut Visibility), With<Drawn>>,
) {
    let given = std::mem::take(&mut given.0);
    if given.is_empty() && diggers.0.is_empty() {
        return;
    }
    let root = digs.root().and_then(|e| Some((e, roots.get(e).ok()?)));
    let Some((root, ground)) = root else {
        for digger in diggers.0.drain().flat_map(|(_, d)| d.drawn) {
            commands.entity(digger).try_despawn();
        }
        return;
    };
    let back = ground.affine().inverse();
    let place = |presence: u64| others.iter().find(|(o, _)| o.presence() == presence);
    for (at, stroke, by) in given {
        // (One's own hands are drawn elsewhere.)
        if place(by).is_none() {
            continue;
        }
        let tool = stroke.3;
        let digger = diggers.0.entry(by).or_insert_with(|| Digger {
            tool,
            at,
            since: 0.0,
            drawn: Vec::new(),
        });
        if digger.tool != tool {
            for old in digger.drawn.drain(..) {
                commands.entity(old).try_despawn();
            }
        }
        (digger.tool, digger.at, digger.since) = (tool, at, 0.0);
    }
    let dt = time.delta_secs();
    diggers.0.retain(|presence, digger| {
        digger.since += dt;
        let body = place(*presence).filter(|_| digger.since < HELD);
        let Some((other, body)) = body else {
            for old in digger.drawn.drain(..) {
                commands.entity(old).try_despawn();
            }
            return false;
        };
        let from = if digger.tool == Tool::Ship {
            let ship = (ships.iter()).find(|(s, _)| s.pilot.as_deref() == Some(&other.name));
            ship.map(|(_, at)| back.transform_point3(at.translation()))
        } else {
            Some(back.transform_point3(body.translation()) + Vec3::Y * crate::player::EYE)
        };
        let Some(eyes) = from else {
            return true;
        };
        // They look at what they strike.
        let look = (digger.at - eyes).normalize_or(Vec3::NEG_Z);
        let turn = Transform::default().looking_to(look, Vec3::Y).rotation;
        // (The tool stays before the chest, wherever the look goes.)
        let level = Transform::default()
            .looking_to(
                look.with_y(look.y * 0.35).normalize_or(Vec3::NEG_Z),
                Vec3::Y,
            )
            .rotation;
        let held = match digger.tool {
            Tool::Pick => {
                let in_hand = swung(digger.since);
                Transform::from_translation(eyes + level * in_hand.translation)
                    .with_rotation(level * in_hand.rotation)
            }
            _ => Transform::from_translation(eyes + level * (LASER_AT - Vec3::Y * 0.2))
                .with_rotation(turn),
        };
        let muzzle = match digger.tool {
            Tool::Ship => eyes,
            _ => held.transform_point(Vec3::new(0.0, 0.005, -0.3)),
        };
        let long = muzzle.distance(digger.at).max(0.01);
        let wide = if digger.tool == Tool::Ship {
            0.09
        } else {
            0.013
        };
        let beam = Transform::from_translation(muzzle.midpoint(digger.at))
            .with_rotation(Quat::from_rotation_arc(
                Vec3::Y,
                (digger.at - muzzle) / long,
            ))
            .with_scale(Vec3::new(wide, long, wide));
        let shines = digger.tool != Tool::Pick && digger.since < LIT;
        if digger.drawn.is_empty() {
            let hand = commands
                .spawn((ChildOf(root), Drawn, held, Visibility::default()))
                .with_children(|hand| {
                    for (_, mesh, paint, at) in bits.parts.iter().filter(|p| p.0 == digger.tool) {
                        hand.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(paint.clone()), *at));
                    }
                })
                .id();
            let light = commands
                .spawn((
                    ChildOf(root),
                    Drawn,
                    Mesh3d(bits.beam.clone()),
                    MeshMaterial3d(bits.light.clone()),
                    beam,
                    crate::ui::shown(shines),
                    NotShadowCaster,
                ))
                .id();
            digger.drawn = vec![hand, light];
        } else {
            for (entity, place, seen) in [
                (digger.drawn[0], held, true),
                (digger.drawn[1], beam, shines),
            ] {
                if let Ok((mut at, mut visible)) = drawn.get_mut(entity) {
                    *at = place;
                    visible.set_if_neq(crate::ui::shown(seen));
                }
            }
        }
        true
    });
}

/// Who digs has both hands on the tool.
fn hold(
    mut commands: Commands,
    diggers: Res<Diggers>,
    others: Query<&Other>,
    models: Query<(Entity, &ChildOf, Has<Holds>), With<Gait>>,
) {
    for (model, body, holds) in &models {
        let digs = (others.get(body.parent()).ok())
            .and_then(|other| diggers.0.get(&other.presence()))
            .is_some_and(|digger| digger.tool != Tool::Ship);
        match (digs, holds) {
            (true, false) => {
                commands.entity(model).insert(Holds);
            }
            (false, true) => {
                commands.entity(model).remove::<Holds>();
            }
            _ => {}
        }
    }
}

/// Something in another's hand.
#[derive(Component)]
struct Drawn;
