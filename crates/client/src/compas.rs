//! Build mode. Every character carries the Compas on their back, in its holder: a small building
//! module. With B it flies out and the player *is* the Compas: seen from it, flying freely
//! (through walls too, to make building easy), they aim at a voxel and take it off or set one
//! against it. B again and the Compas is back in its holder.
//!
//! On a world's ground too: what one sets there begins a base, which stays for everyone.
//!
//! Stations, ships and bases are only changed by players this way. Each change is sent to the server,
//! kept there and passed on to everyone aboard ([`RemoteEdits`]). The Compas aims at whatever is
//! nearest, the station or a ship, and changes that. N starts a new ship: its piloting post,
//! where the place box is, turned the way the Compas looks ([`crate::ship`]); Shift+N a whole
//! mining drone, standing there ([`mmo_protocol::drone`]). R changes how large a piece it sets
//! ([`crate::brush`]).
//!
//! On a ship, X does the same on its other side at once, and G fills or empties all that is between
//! two corners. Afloat in space, one works on one's own ship, level with it. What a ship is worth in
//! a fight, and copies of it: `workshop.rs`.

use crate::lang::t;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use mmo_protocol::logic::{Kind, Spot};
use mmo_protocol::small::{SPLIT, Small, SmallEdit};
use mmo_protocol::world::Id;
use mmo_protocol::{ClientMessage, MAX_BASE_REACH, VoxelEdit};

use crate::ship::{Ship, ShipGrid, place_in, within_reach};
use mmo_protocol::nav::{Frame, Site};

use crate::avatar::{COMPAS_DOCK, DockedCompas, HIP};
use crate::brush::{self, Change, Piece};
use crate::net::Connection;
use crate::player::{CameraRig, Footing, Player, Underfoot};
use crate::station::{Insides, Station};
use crate::voxel::{AIR, Finish, Grid, Voxel, VoxelBody};
use crate::{InGame, Screen};

/// Metres a second, and holding Shift.
const SPEED: f32 = 5.0;
const FAST: f32 = 20.0;
/// How much slower it goes to set voxels smaller than a cell.
const FINELY: f32 = 0.4;
/// Within a face or before it, in cells: less than half the smallest voxel.
const SKIN: f32 = 0.001;
/// How far the Compas reaches to place or take off a voxel, in metres.
const REACH: f32 = 10.0;
/// How far it may fly from the body.
const LEASH: f32 = 600.0;
/// How many changes can be undone.
const UNDO: usize = 1000;

pub struct CompasPlugin;

impl Plugin for CompasPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RemoteEdits>()
            .init_resource::<Placed>()
            .add_systems(OnEnter(Screen::Playing), know_placed)
            .add_systems(
                OnEnter(Screen::Playing),
                (
                    start,
                    spawn_hud,
                    spawn_cursor.after(crate::station::spawn_station),
                ),
            )
            .add_systems(
                Update,
                (
                    toggle.run_if(crate::loading::loaded),
                    resize,
                    tools,
                    fly,
                    aim,
                    act,
                    new_ship,
                    apply_remote,
                    show_hud,
                    show_cursor,
                )
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The Compas: in its holder or flying, where, and what it holds.
#[derive(Resource)]
pub struct Compas {
    pub active: bool,
    /// Where it flies, in the frame the player stands in (the station's, or a world's ground).
    pub at: Vec3,
    /// The paint it sets: the one in hand on the belt (`inventory.rs`).
    paint: Voxel,
    /// A paint taken from a voxel with the middle button, for the belt to take.
    pub picked: Option<Voxel>,
    /// What is aimed at.
    target: Option<Aim>,
    /// The ground aimed at, where nothing is built yet: a point of it.
    ground: Option<Vec3>,
    /// When a base was last begun: one at a time, until the server answers.
    begun: f64,
    /// How large a piece it sets, and the finest there may be here ([`crate::brush`]).
    grain: i8,
    finest: u8,
    /// On a ship, both sides at once.
    pub mirror: bool,
    /// A click is a corner, and the next one does all that is between them.
    pub volume: bool,
    /// The first corner: of which body, and whether it is to be filled (or emptied).
    corner: Option<(Entity, IVec3, bool)>,
    /// The changes made, to undo them: to which body, and what puts back what was there.
    undo: Vec<(Entity, Option<u64>, Vec<Change>)>,
}

/// A voxel aimed at: of which body (the station's insides, or a ship by id), which voxel, and
/// the face of it the aim meets.
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    pub body: Entity,
    pub ship: Option<u64>,
    pub cell: IVec3,
    pub normal: IVec3,
    /// Where, in cells of its grid.
    pub point: Vec3,
}

impl Aim {
    /// What a click takes off: an active block whole, whatever the size in hand.
    fn taken(&self, grid: &Grid, grain: i8) -> Piece {
        let inside = self.point - self.normal.as_vec3() * SKIN;
        let (small, voxel) = grid.leaf(self.cell, inside);
        let active = voxel != SPLIT && grid.finish(voxel) == Finish::Screen;
        let grain = if active { small.grain as i8 } else { grain };
        Piece::at(inside, -self.normal, grain)
    }

    /// The block it is on: the cell, or the small active block in it.
    pub fn spot(&self, grid: &Grid) -> Spot {
        let inside = self.point - self.normal.as_vec3() * SKIN;
        match grid.leaf(self.cell, inside) {
            (small, voxel) if Kind::of(voxel).is_some() => Spot::new(self.cell.to_array(), small),
            _ => self.cell.to_array().into(),
        }
    }

    /// Where a piece goes, against the face aimed at.
    fn set(&self, grain: i8) -> Piece {
        Piece::at(
            self.point + self.normal.as_vec3() * SKIN,
            self.normal,
            grain,
        )
    }
}

/// The bodies the Compas changes: the station's insides, the ships and the bases, where they are (in
/// their frames).
pub type Bodies<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut VoxelBody,
        &'static Transform,
        Option<&'static Ship>,
    ),
    Or<(With<Insides>, With<Ship>)>,
>;

impl Compas {
    /// The voxel aimed at.
    pub fn aimed(&self) -> Option<Aim> {
        self.target
    }

    /// Whether it aims at the ground.
    pub fn on_ground(&self) -> bool {
        self.ground.is_some()
    }

    /// The ground aimed at, as a cell of the nearest base: the one that would stand on it.
    pub fn ground_cell(&self, bodies: &Bodies, here: Frame) -> Option<(Entity, u64, IVec3)> {
        let ships = bodies.iter().filter_map(|(e, b, t, s)| Some((e, b, t, s?)));
        let (body, id, place) = base_for(over(self.ground?, 0), here, ships)?;
        Some((body, id, place.floor().as_ivec3()))
    }

    /// The paint it sets now.
    pub fn paint(&self) -> Option<Voxel> {
        self.active.then_some(self.paint)
    }

    /// The size of what it sets of that paint: an active block is a cell at most, and those that
    /// act on the world no less.
    fn size(&self, grid: &Grid) -> i8 {
        match Kind::of(self.paint) {
            Some(kind) if kind.may_be_small() => self.grain.max(0),
            _ if grid.finish(self.paint) == Finish::Screen => 0,
            _ => self.grain,
        }
    }

    /// What it sets from now on.
    pub fn hold(&mut self, paint: Voxel) {
        self.paint = paint;
    }

    /// The size of what it sets (for the capture scenarios).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn set_grain(&mut self, grain: i8) {
        self.grain = grain;
    }

    /// Out of the holder, at once, there (for the capture scenarios).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn fly_out(&mut self, at: Vec3) {
        self.active = true;
        self.at = at;
    }
}

/// Changes to the station made by others, waiting to be applied.
#[derive(Resource, Default)]
pub struct RemoteEdits(pub Vec<Remote>);

pub enum Remote {
    Whole(VoxelEdit),
    Small(SmallEdit),
}

impl Remote {
    /// Where it sets a block that holds a world, if it does.
    pub fn world_at(&self) -> Option<(Option<u64>, Spot)> {
        let (ship, at, small, voxel) = match self {
            Remote::Whole(e) => (e.ship, e.at, Small::WHOLE, e.voxel),
            Remote::Small(e) => (e.ship, e.at, e.small, e.voxel),
        };
        (Kind::of(voxel) == Some(Kind::World)).then_some((ship, Spot::new(at, small)))
    }
}

impl From<VoxelEdit> for Remote {
    fn from(edit: VoxelEdit) -> Self {
        Remote::Whole(edit)
    }
}

impl From<SmallEdit> for Remote {
    fn from(edit: SmallEdit) -> Self {
        Remote::Small(edit)
    }
}

/// The station's voxels that players set: those alone may be taken off (the server says no to the
/// others, for the places of the story are everyone's).
#[derive(Resource, Default)]
pub struct Placed(HashSet<[i32; 3]>);

impl Placed {
    pub fn has(&self, at: [i32; 3]) -> bool {
        self.0.contains(&at)
    }

    fn heard(&mut self, at: [i32; 3], small: Small, voxel: Voxel) {
        if voxel != AIR {
            self.0.insert(at);
        } else if small == Small::WHOLE {
            self.0.remove(&at);
        }
        // (Small ones taken off: there may be others in the cell, and if not, nothing to take.)
    }
}

fn know_placed(session: Res<crate::Session>, mut placed: ResMut<Placed>) {
    placed.0.clear();
    for edit in &session.welcome.station_edits {
        placed.heard(edit.at, Small::WHOLE, edit.voxel);
    }
}

/// Whether the player is the Compas now.
pub fn building(compas: Option<Res<Compas>>) -> bool {
    compas.is_some_and(|c| c.active)
}

fn start(mut commands: Commands, session: Res<crate::Session>) {
    commands.insert_resource(Compas {
        active: false,
        at: Vec3::ZERO,
        paint: 1,
        picked: None,
        target: None,
        ground: None,
        begun: f64::NEG_INFINITY,
        grain: 0,
        mirror: false,
        volume: false,
        corner: None,
        finest: session.welcome.grain.min(mmo_protocol::small::FINEST),
        undo: Vec::new(),
    });
}

fn look_of(rig: &CameraRig) -> Quat {
    // (Out in space, level with the ship one works on.)
    rig.tilt * Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch)
}

/// From how far one's ship is worked on, afloat, metres from its hull.
const AFLOAT: f32 = 60.0;

/// B: out of the holder, or back into it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut compas: ResMut<Compas>,
    players: Query<(&Player, &Transform, &crate::player::Footing)>,
    mut docked: Query<&mut Visibility, With<DockedCompas>>,
    helm: Option<Res<crate::ship::Helm>>,
    (ghost, suit, descent): (
        Res<crate::ghost::Ghost>,
        Res<crate::suit::Suit>,
        Res<crate::dig::descent::Descent>,
    ),
    (time, session, mut rig, mut autopilot): (
        Res<Time>,
        Res<crate::Session>,
        ResMut<CameraRig>,
        ResMut<crate::travel::Autopilot>,
    ),
    ships: Query<(&Ship, &Transform), Without<Player>>,
) {
    // (Who only looks on has none in hand.)
    let away = ghost.on && compas.active;
    let asked = keys.just_pressed(KeyCode::KeyB) && !ghost.on;
    if !away && (!asked || helm.is_some_and(|h| h.ship.is_some())) {
        return;
    }
    let Ok((player, body, footing)) = players.single() else {
        return;
    };
    // Aboard the station, on Special's platform, on the ground of a world, or afloat.
    let stands = footing.frame.has_deck() || matches!(footing.frame, Frame::Ground { .. });
    if !away && !stands && !suit.on {
        return;
    }
    if suit.on && !compas.active {
        // One's own ship near, if there is one, gives the up and the down.
        let near = (ships.iter())
            .filter(|(s, _)| s.frame == footing.frame && s.owner == session.name && !s.wrecked)
            .map(|(s, at)| (at.translation.distance(body.translation) - s.extent, at))
            .filter(|(far, _)| *far < AFLOAT)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, at)) = near else {
            let far = t(
                "Out here one works on one's own ship: come nearer to it",
                "Ici on travaille sur son propre vaisseau : approchez-vous-en",
            );
            autopilot.notice = Some((far.into(), time.elapsed_secs_f64() + 4.0));
            return;
        };
        let look = at.rotation.inverse() * suit.look;
        let (yaw, pitch, _) = look.to_euler(EulerRot::YXZ);
        (rig.yaw, rig.pitch, rig.tilt) = (yaw, pitch.clamp(-1.55, 1.55), at.rotation);
    }
    compas.corner = None;
    compas.active = !compas.active;
    if compas.active {
        // (Down a hole there is no room to look over one's own back: from before the eyes.)
        let from = if descent.depth > 1.0 {
            Vec3::new(0.0, 0.62, -0.32)
        } else {
            COMPAS_DOCK
        };
        compas.at = if suit.on {
            body.translation + suit.look * Vec3::new(0.0, 0.4, -0.8)
        } else {
            body.translation + Vec3::Y * HIP + Quat::from_rotation_y(player.heading) * from
        };
    }
    compas.target = None;
    compas.ground = None;
    for mut visibility in &mut docked {
        *visibility = if compas.active {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
}

/// R: the next size of what is set, finer each time, a metre after the finest; with Shift, larger.
fn resize(keys: Res<ButtonInput<KeyCode>>, mut compas: ResMut<Compas>) {
    if compas.active && keys.just_pressed(KeyCode::KeyR) {
        let larger = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        compas.grain = brush::next(compas.grain, compas.finest, larger);
    }
}

/// Both sides at once, and whole volumes: the keys, and what they are now, for a moment.
pub const MIRROR: KeyCode = KeyCode::KeyX;
pub const VOLUME: KeyCode = KeyCode::KeyG;

fn tools(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut compas: ResMut<Compas>,
    mut autopilot: ResMut<crate::travel::Autopilot>,
) {
    if !compas.active {
        return;
    }
    let mut say = |text: &str| {
        autopilot.notice = Some((text.to_string(), time.elapsed_secs_f64() + 3.0));
    };
    if keys.just_pressed(MIRROR) {
        compas.mirror = !compas.mirror;
        say(if compas.mirror {
            t(
                "Both sides of a ship at once",
                "Les deux côtés du vaisseau à la fois",
            )
        } else {
            t("One side at a time", "Un seul côté à la fois")
        });
    }
    if keys.just_pressed(VOLUME) {
        compas.volume = !compas.volume;
        compas.corner = None;
        say(if compas.volume {
            t(
                "Whole volumes: a click on each of two corners",
                "Des volumes entiers : un clic à chacun des deux coins",
            )
        } else {
            t("Piece by piece", "Pièce par pièce")
        });
    }
}

/// How far a notch of the wheel takes the Compas along its look, and how fast it gets there.
const NOTCH: f32 = 1.4;
const GLIDE: f32 = 11.0;

/// Flying: ZQSD along the view, Space up, Ctrl or C down, Shift faster; with Shift the wheel
/// goes nearer to what is looked at, and farther (alone, it goes along the belt: `inventory.rs`).
#[allow(clippy::too_many_arguments)]
fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    (scroll, mouse): (Res<AccumulatedMouseScroll>, Res<crate::player::Mouse>),
    mut left: Local<f32>,
    rig: Res<CameraRig>,
    mut compas: ResMut<Compas>,
    (underfoot, digs): (Res<Underfoot>, Res<crate::dig::Digs>),
    players: Query<&Transform, With<Player>>,
) {
    if !compas.active {
        *left = 0.0;
        return;
    }
    let look = look_of(&rig);
    let mut wish = Vec3::ZERO;
    if keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
        wish += look * Vec3::NEG_Z;
    }
    if keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
        wish -= look * Vec3::NEG_Z;
    }
    if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
        wish -= look * Vec3::X;
    }
    if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
        wish += look * Vec3::X;
    }
    let up = rig.tilt * Vec3::Y;
    if keys.pressed(KeyCode::Space) {
        wish += up;
    }
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::KeyC]) {
        wish -= up;
    }
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let finely = if compas.grain > 0 { FINELY } else { 1.0 };
    let speed = finely * if shift { FAST } else { SPEED };
    // (Two fingers do it on a phone. With Shift, a browser turns the wheel's way aside.)
    if (shift || crate::touch::on()) && !mouse.open {
        let mut turned = *scroll;
        turned.delta.y += turned.delta.x;
        *left += crate::player::notches(&turned) * NOTCH * finely;
    }
    let glides = *left * (1.0 - (-GLIDE * time.delta_secs()).exp());
    *left -= glides;
    let mut at = compas.at
        + wish.normalize_or_zero() * speed * time.delta_secs().min(0.05)
        + look * Vec3::NEG_Z * glides;
    if let Ok(body) = players.single() {
        let from = body.translation + Vec3::Y * HIP;
        let off = at - from;
        if off.length() > LEASH {
            at = from + off.normalize() * LEASH;
        }
    }
    // (Not into the ground of a world.)
    if let Some(site) = &underfoot.0 {
        // (Where it is dug, it goes down the hole, and stops at its walls.)
        if digs.density(site, at).is_none() {
            at.y = at.y.max(site.height(at.x, at.z) + 0.3);
        } else if digs.solid(site, at) && !digs.solid(site, compas.at) {
            at = compas.at;
        } else {
            at.y = at.y.max(digs.ground(site, at) + 0.12);
        }
    }
    compas.at = at;
}

/// Where a look meets a world's ground, dug or not, within reach.
fn meet_ground(
    site: &Site,
    digs: &crate::dig::Digs,
    from: Vec3,
    look: Vec3,
    reach: f32,
) -> Option<f32> {
    let step = 0.06;
    (1..=(reach / step) as i32)
        .map(|k| k as f32 * step)
        .find(|d| digs.solid(site, from + look * *d))
}

/// A point of a wall of rock drawn back from it, for a voxel of this size to stand against it; a point
/// of the ground as it is.
fn off_wall(site: &Site, digs: &crate::dig::Digs, point: Vec3, look: Vec3, size: f32) -> Vec3 {
    if digs.density(site, point).is_none() {
        return point;
    }
    let ahead = look.with_y(0.0).normalize_or_zero();
    let open = point - ahead * 0.25;
    // (Nothing under it, right before the wall.)
    if digs.solid(site, open - Vec3::Y * 0.2) || !digs.solid(site, point + ahead * 0.15) {
        point
    } else {
        point - ahead * size * 0.5
    }
}

/// What the Compas aims at: straight ahead of it, the nearest voxel of the station, a ship or a base,
/// or the ground of the world it is on.
fn aim(
    rig: Res<CameraRig>,
    mut compas: ResMut<Compas>,
    (underfoot, digs): (Res<Underfoot>, Res<crate::dig::Digs>),
    feet: Query<&Footing, With<Player>>,
    bodies: Bodies,
) {
    if !compas.active {
        return;
    }
    let look = look_of(&rig) * Vec3::NEG_Z;
    let from = compas.at;
    let here = feet.single().map_or(Frame::Station, |f| f.frame);
    let met = meet_with_distance(&bodies, from, look, REACH, here);
    let ground = underfoot
        .0
        .as_ref()
        .and_then(|site| meet_ground(site, &digs, from, look, REACH))
        .filter(|d| met.is_none_or(|(_, voxel)| *d < voxel));
    let size = mmo_protocol::small::size_of(compas.grain.max(0)) as f32;
    compas.ground = ground
        .zip(underfoot.0.as_ref())
        .map(|(d, site)| off_wall(site, &digs, from + look * d, look, size));
    compas.target = met.filter(|_| ground.is_none()).map(|(aim, _)| aim);
}

/// The first voxel a ray meets among the bodies of the frame one is in, within `reach` metres.
pub fn meet(bodies: &Bodies, from: Vec3, look: Vec3, reach: f32, here: Frame) -> Option<Aim> {
    meet_with_distance(bodies, from, look, reach, here).map(|(aim, _)| aim)
}

fn meet_with_distance(
    bodies: &Bodies,
    from: Vec3,
    look: Vec3,
    reach: f32,
    here: Frame,
) -> Option<(Aim, f32)> {
    bodies
        .iter()
        // (The station's insides are no ship.)
        .filter(|(_, _, _, ship)| match ship {
            Some(ship) => ship.frame == here && ship.warp.is_none(),
            None => here == Frame::Station,
        })
        .filter_map(|(entity, body, at, ship)| {
            let inverse = at.compute_affine().inverse();
            let local = inverse.transform_point3(from);
            let way = inverse.transform_vector3(look).normalize_or(Vec3::NEG_Z);
            let hit = body.grid.cast(local, way, reach)?;
            let aim = Aim {
                body: entity,
                ship: ship.map(|s| s.id),
                cell: hit.cell,
                normal: hit.normal,
                point: (local + way * hit.far - body.grid.origin) / body.grid.scale,
            };
            Some((aim, hit.far))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The base a voxel set on the ground there would go to, and where in it (in cells): the nearest
/// with room there.
fn base_for<'a>(
    point: Vec3,
    here: Frame,
    bodies: impl Iterator<Item = (Entity, &'a VoxelBody, &'a Transform, &'a Ship)>,
) -> Option<(Entity, u64, Vec3)> {
    bodies
        .filter(|(_, _, _, ship)| ship.base.is_some() && ship.frame == here)
        .filter_map(|(entity, body, at, ship)| {
            let local = at.compute_affine().inverse().transform_point3(point);
            let place = (local - body.grid.origin) / body.grid.scale;
            let far = place.floor().as_ivec3().abs().max_element();
            (far <= MAX_BASE_REACH).then_some((far, (entity, ship.id, place)))
        })
        .min_by_key(|(far, _)| *far)
        .map(|(_, found)| found)
}

/// How far over the ground's blocks a base begun at a point stands (below zero in a hole); none, right
/// on them.
fn under(site: &Site, point: Vec3) -> f32 {
    if (point.y - site.height(point.x, point.z)).abs() < 0.15 {
        return 0.0;
    }
    // (Counted from the ground in the middle of its frame, as the server does: the ground's blocks may
    // be finer than the columns that name frames.)
    let [x, _, z] = site
        .seen_from_here(site.frame_under(point.x, point.z))
        .map_or(point.to_array(), |(at, _)| at);
    point.y - site.height(x, z)
}

/// Just over the ground aimed at: in the voxel that would stand on it.
fn over(point: Vec3, grain: i8) -> Vec3 {
    let size = mmo_protocol::small::size_of(grain.max(0)) as f32;
    point + Vec3::Y * size * 0.4
}

enum Ask {
    /// What was there before.
    Back(Vec<Change>),
    Take(Piece),
    Fill(Piece, Voxel),
    /// All these cells, filled where nothing is, or emptied.
    Volume(Vec<IVec3>, Voxel),
}

/// What is to be set, turned as it is to be: away from what it is set on; but a ship's weapons all
/// look ahead, or they would not shoot.
fn laid(paint: Voxel, ship: bool, normal: IVec3) -> Voxel {
    use mmo_protocol::arms::AHEAD;
    let weapon = Kind::of(paint).is_some_and(Kind::is_weapon);
    let way = if ship && weapon {
        AHEAD
    } else {
        normal.to_array()
    };
    mmo_protocol::logic::turned(paint, way)
}

/// The corner of a volume a click is: the cell aimed at, or the one before its face.
fn corner_of(aim: &Aim, fills: bool) -> IVec3 {
    if fills {
        aim.cell + aim.normal
    } else {
        aim.cell
    }
}

/// Left click takes the voxel aimed at off, right click sets one against it, the middle button
/// takes its paint (for the belt, `inventory.rs`), Backspace undoes. A ship's core is taken
/// off only when nothing else of it is left: the ship is gone then.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn act(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<crate::player::Mouse>,
    connection: Option<Res<Connection>>,
    (mut compas, mut placed, mut autopilot): (
        ResMut<Compas>,
        ResMut<Placed>,
        ResMut<crate::travel::Autopilot>,
    ),
    mut bodies: Bodies,
    (time, underfoot, feet, mut worlds): (
        Res<Time>,
        Res<Underfoot>,
        Query<&Footing, With<Player>>,
        ResMut<crate::worlds::Worlds>,
    ),
    mut was_held: Local<bool>,
) {
    let mut too_large = None;
    let held = mouse.held;
    // The click that takes the mouse is only that.
    let ready = held && *was_held;
    *was_held = held;
    if !compas.active {
        return;
    }
    if !ready {
        return;
    }
    let send = |at: IVec3, small: Small, voxel: Voxel, ship: Option<u64>, world: Option<Id>| {
        let Some(connection) = &connection else {
            return;
        };
        let at = at.to_array();
        connection.send(if let Some(world) = world {
            ClientMessage::PutWorld {
                ship,
                at: Spot::new(at, small),
                world,
            }
        } else if small == Small::WHOLE {
            ClientMessage::Edit {
                edit: VoxelEdit { at, voxel, ship },
            }
        } else {
            ClientMessage::Carve {
                edit: SmallEdit {
                    at,
                    small,
                    voxel,
                    ship,
                },
            }
        });
    };
    // The base the ground aimed at is of.
    let standing = compas.ground.and_then(|point| {
        let here = feet.single().map_or(Frame::Station, |f| f.frame);
        let ships = bodies.iter().filter_map(|(e, b, t, s)| Some((e, b, t, s?)));
        let (body, id, place) = base_for(over(point, compas.grain), here, ships)?;
        let size = compas.size(&bodies.get(body).ok()?.1.grid);
        Some((body, id, Piece::at(place, IVec3::Y, size)))
    });
    let mut aimed = compas.target.and_then(|aim| {
        let grid = &bodies.get(aim.body).ok()?.1.grid;
        Some((aim.taken(grid, compas.grain), aim.set(compas.size(grid))))
    });
    let of_ship = (compas.target.and_then(|aim| bodies.get(aim.body).ok()))
        .is_some_and(|(_, _, _, s)| s.is_some_and(|s| s.base.is_none()));
    let mut change = |compas: &mut Compas, body: Entity, ship: Option<u64>, ask: Ask| {
        let Ok((_, mut target, _, of)) = bodies.get_mut(body) else {
            return;
        };
        let base = of.is_some_and(|s| s.base.is_some());
        if of.is_some_and(|s| s.starter) {
            let lent = t(
                "This ship stays as it is: N makes a copy of it, in blocks to change",
                "Ce vaisseau reste tel quel : N en fait une copie, en blocs à modifier",
            );
            autopilot.notice = Some((lent.into(), time.elapsed_secs_f64() + 4.0));
            return;
        }
        let undoing = matches!(ask, Ask::Back(_));
        let both = compas.mirror && ship.is_some() && !base && !undoing;
        let mut changes = match ask {
            Ask::Back(changes) => changes,
            Ask::Take(piece) => piece.take(&target.grid),
            Ask::Fill(piece, paint) => piece.fill(&target.grid, paint),
            Ask::Volume(cells, paint) => (cells.into_iter())
                .filter(|cell| {
                    let node = target.grid.node(*cell);
                    paint == AIR || node.part(Small::WHOLE).all(&|v| v == AIR)
                })
                .map(|cell| (cell, Small::WHOLE, paint))
                .collect(),
        };
        if both {
            let mut done: HashSet<(IVec3, Small)> = changes.iter().map(|c| (c.0, c.1)).collect();
            for k in 0..changes.len() {
                let (cell, small, voxel) = brush::mirror(changes[k]);
                let node = target.grid.node(cell);
                let room = voxel == AIR || node.part(small).all(&|v| v == AIR);
                if room && done.insert((cell, small)) {
                    changes.push((cell, small, voxel));
                }
            }
        }
        let (mut back, mut refused) = (Vec::new(), false);
        for (at, small, voxel) in changes {
            if base {
                if at.abs().max_element() > MAX_BASE_REACH {
                    continue;
                }
            } else if ship.is_some() {
                // The core: only the last of a ship, and taken off by the server.
                if at == IVec3::ZERO {
                    if voxel == AIR && target.grid.voxels().nth(1).is_none() {
                        send(at, Small::WHOLE, voxel, ship, None);
                    }
                    continue;
                }
                if !within_reach(at) {
                    continue;
                }
            }
            let before = target.grid.node(at).leaves_in(small);
            if before.iter().all(|(_, v)| *v == voxel) {
                continue;
            }
            // (A block that holds a world: which; without one, there is nothing to set.)
            let world = if Kind::of(voxel) == Some(Kind::World) {
                let world = if undoing {
                    worlds.was(ship, Spot::new(at.to_array(), small))
                } else {
                    worlds.hand
                };
                if world.is_none() {
                    autopilot.notice = Some((worlds.in_hand(), time.elapsed_secs_f64() + 5.0));
                    continue;
                }
                world
            } else {
                None
            };
            if ship.is_none() {
                if voxel == AIR && !placed.0.contains(&at.to_array()) {
                    refused = true;
                    continue;
                }
                placed.heard(at.to_array(), small, voxel);
            }
            // (What was in many parts: emptied, then those that were there.)
            if before.len() > 1 {
                back.push((at, small, AIR));
            }
            let many = before.len() > 1;
            let there = before.into_iter().filter(|(_, v)| !many || *v != AIR);
            back.extend(there.map(|(s, v)| (at, s, v)));
            if small == Small::WHOLE {
                target.set(at, voxel);
            } else {
                target.carve(at, small, voxel);
            }
            if let Some(world) = world {
                worlds.put(ship, Spot::new(at.to_array(), small), world);
            }
            send(at, small, voxel, ship, world);
        }
        if refused && back.is_empty() {
            autopilot.notice = Some((
                t(
                    "The station itself cannot be taken apart",
                    "La station elle-même ne se démonte pas",
                )
                .into(),
                time.elapsed_secs_f64() + 2.5,
            ));
        }
        if !undoing && !back.is_empty() {
            compas.undo.push((body, ship, back));
            if compas.undo.len() > UNDO {
                compas.undo.remove(0);
            }
        }
    };
    if keys.just_pressed(KeyCode::Backspace)
        && let Some((body, ship, back)) = compas.undo.pop()
    {
        change(&mut compas, body, ship, Ask::Back(back));
    }
    if let (Some(point), Some(site)) = (compas.ground, &underfoot.0)
        && buttons.just_pressed(MouseButton::Right)
    {
        // On the ground: in the base that is there, or the first voxel of a new one.
        let paint = compas.paint;
        let now = time.elapsed_secs_f64();
        if let Some((body, id, piece)) = standing {
            change(&mut compas, body, Some(id), Ask::Fill(piece, paint));
        } else if now - compas.begun > 2.0
            // (A base does not begin with a world: the server says no.)
            && Kind::of(paint) != Some(Kind::World)
            && let Some(connection) = &connection
        {
            compas.begun = now;
            connection.send(ClientMessage::Found {
                frame: site.frame_under(point.x, point.z),
                voxel: paint,
                height: under(site, point),
            });
        }
        return;
    }
    let (Some(aim), Some((taken, set))) = (compas.target, aimed.take()) else {
        return;
    };
    let paint = laid(compas.paint, of_ship, aim.normal);
    let (takes, fills) = (
        buttons.just_pressed(MouseButton::Left),
        buttons.just_pressed(MouseButton::Right) && aim.normal != IVec3::ZERO,
    );
    // (Worlds held in blocks are set one by one.)
    if compas.volume && (takes || fills) && !(fills && Kind::of(paint) == Some(Kind::World)) {
        let here = corner_of(&aim, fills);
        match compas.corner.take() {
            // The second corner, of the same kind: all that is between.
            Some((body, first, filled)) if body == aim.body && filled == fills => {
                if let Some(cells) = brush::volume(first, here) {
                    let paint = if fills { paint } else { AIR };
                    change(&mut compas, body, aim.ship, Ask::Volume(cells, paint));
                } else {
                    compas.corner = Some((body, first, filled));
                    let large = t(
                        "Too large at once: 4,096 blocks at most",
                        "Trop grand d'un coup : 4 096 blocs au plus",
                    );
                    too_large = Some(large);
                }
            }
            _ => compas.corner = Some((aim.body, here, fills)),
        }
    } else if takes {
        change(&mut compas, aim.body, aim.ship, Ask::Take(taken));
    } else if fills {
        // (A laser looks away from what it is set on.)
        change(&mut compas, aim.body, aim.ship, Ask::Fill(set, paint));
    }
    if let Some(large) = too_large {
        autopilot.notice = Some((large.into(), time.elapsed_secs_f64() + 3.0));
    }
    if buttons.just_pressed(MouseButton::Middle)
        && let Ok((_, body, _, _)) = bodies.get(aim.body)
    {
        let inside = aim.point - aim.normal.as_vec3() * SKIN - aim.cell.as_vec3();
        let paint = body.grid.node(aim.cell).at_point(inside.to_array());
        let paint = mmo_protocol::logic::unlit(paint);
        if paint != AIR {
            // (As the catalogue has it: a laser's way is not picked.)
            let kind = mmo_protocol::logic::Kind::of(paint);
            compas.picked = Some(kind.map_or(paint, |k| k.paint()));
        }
    }
}

/// A drone that fights.
pub const SENTRY: KeyCode = KeyCode::KeyT;

/// N: a new ship, its core where the place box is (or just ahead when nothing is aimed at), its
/// nose the way the Compas looks, by quarter turns, so its voxels line up with the station's. T: a
/// drone that fights, whole, in the same way.
#[allow(clippy::too_many_arguments)]
fn new_ship(
    keys: Res<ButtonInput<KeyCode>>,
    rig: Res<CameraRig>,
    connection: Option<Res<Connection>>,
    (compas, session): (Res<Compas>, Res<crate::Session>),
    (time, wallet, mode, mut autopilot): (
        Res<Time>,
        Res<crate::market::Wallet>,
        Res<crate::ghost::Playing>,
        ResMut<crate::travel::Autopilot>,
    ),
    feet: Query<&Footing, With<Player>>,
    bodies: Bodies,
) {
    let sentry = keys.just_pressed(SENTRY);
    // (On a ship of one's own, N is a copy of it: `workshop.rs`.)
    if !sentry
        && compas.target.is_some_and(|aim| {
            (bodies.get(aim.body).ok()).is_some_and(|(_, _, _, s)| {
                s.is_some_and(|s| s.base.is_none() && s.owner == session.name)
            })
        })
    {
        return;
    }
    // (Ships are built at the station, on Special's platform, or afloat by one's own.)
    let here = feet.single().map(|f| f.frame).ok();
    let here = here.filter(|f| !matches!(f, Frame::Ground { .. }));
    let asked = compas.active && (sentry || keys.just_pressed(KeyCode::KeyN));
    let Some(here) = here.filter(|_| asked) else {
        return;
    };
    let quarter = std::f32::consts::FRAC_PI_2;
    let turn = rig.tilt * Quat::from_rotation_y((rig.yaw / quarter).round() * quarter);
    let up = rig.tilt * Vec3::Y;
    let ahead = compas.at + look_of(&rig) * Vec3::NEG_Z * 2.0;
    let at = compas
        .target
        .filter(|aim| aim.normal != IVec3::ZERO)
        .and_then(|aim| {
            let (_, body, at, _) = bodies.get(aim.body).ok()?;
            Some(at.transform_point(body.grid.center(aim.cell + aim.normal)))
        })
        .unwrap_or(ahead);
    // (A drone stands on its skids on what is aimed at, not in it.)
    let drone = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let at = if sentry {
        // (Out in space, clear of what one looks at.)
        let clear = if here.has_deck() { 0.0 } else { 2.0 };
        at + up * (mmo_protocol::drone::SENTRY_HEIGHT + clear)
    } else if drone {
        at + up * mmo_protocol::drone::HEIGHT
    } else {
        at
    };
    let place = place_in(&Transform::from_translation(at).with_rotation(turn), here);
    let Some(connection) = &connection else {
        return;
    };
    if !sentry {
        connection.send(ClientMessage::NewShip { place, drone });
        return;
    }
    let price = mmo_protocol::modes::SENTRY_PRICE;
    let poor = mode.0 == mmo_protocol::Mode::Survival && wallet.0.photons < price;
    let said = if poor {
        format!(
            "{} {price} photons",
            t("A sentry costs", "Une sentinelle coûte")
        )
    } else {
        connection.send(ClientMessage::Sentry { place });
        t(
            "A sentry: E on its switch and it goes after your foes",
            "Une sentinelle : E sur son activateur et elle part à l'assaut de vos ennemis",
        )
        .to_string()
    };
    autopilot.notice = Some((said, time.elapsed_secs_f64() + 5.0));
}

/// Others' changes, as the server passes them on.
pub fn apply_remote(
    mut remote: ResMut<RemoteEdits>,
    mut placed: ResMut<Placed>,
    ships: Option<Res<ShipGrid>>,
    mut bodies: Bodies,
) {
    let Some(ships) = ships else {
        return;
    };
    for edit in remote.0.drain(..) {
        let (at, voxel, of, small) = match edit {
            Remote::Whole(e) => (e.at, e.voxel, e.ship, Small::WHOLE),
            Remote::Small(e) => (e.at, e.voxel, e.ship, e.small),
        };
        if of.is_none() {
            placed.heard(at, small, voxel);
        }
        let at = IVec3::from_array(at);
        if voxel >= ships.core || !small.is_sane() {
            continue;
        }
        if let Some((_, mut body, _, ship)) = bodies
            .iter_mut()
            .find(|(_, _, _, ship)| ship.map(|s| s.id) == of)
        {
            // (Not a ship's core.)
            if at == IVec3::ZERO && ship.is_some_and(|s| s.base.is_none()) {
                continue;
            }
            if small == Small::WHOLE {
                body.set(at, voxel);
            } else {
                body.carve(at, small, voxel);
            }
        }
    }
}

/// The box round the voxel aimed at, and the one where a new voxel would go.
#[derive(Component)]
struct AimBox;
#[derive(Component)]
struct PlaceBox;
/// The same on the ship's other side, while both are worked on.
#[derive(Component)]
struct TwinBox;

/// The two boxes of the aim, hanging from the station, hidden until there is something to aim at.
fn spawn_cursor(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stations: Query<Entity, With<Station>>,
) {
    let Ok(station) = stations.single() else {
        return;
    };
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let glass = |materials: &mut Assets<StandardMaterial>, color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        })
    };
    commands.spawn((
        TwinBox,
        Mesh3d(cube.clone()),
        MeshMaterial3d(glass(&mut materials, Color::srgba(0.75, 0.7, 1.0, 0.4))),
        Transform::default(),
        Visibility::Hidden,
        ChildOf(station),
    ));
    commands.spawn((
        AimBox,
        Mesh3d(cube.clone()),
        MeshMaterial3d(glass(&mut materials, Color::srgba(1.0, 0.9, 0.6, 0.35))),
        Transform::default(),
        Visibility::Hidden,
        ChildOf(station),
    ));
    commands.spawn((
        PlaceBox,
        Mesh3d(cube),
        MeshMaterial3d(glass(&mut materials, Color::srgba(1.0, 1.0, 1.0, 0.5))),
        Transform::default(),
        Visibility::Hidden,
        ChildOf(station),
    ));
}

/// The voxel aimed at, lit up; where a new one would go, in its paint.
#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn show_cursor(
    mut commands: Commands,
    compas: Res<Compas>,
    ships: Option<Res<ShipGrid>>,
    players: Query<(&Footing, &ChildOf), With<Player>>,
    boxes: Query<(Entity, &ChildOf), Or<(With<AimBox>, With<PlaceBox>, With<TwinBox>)>>,
    bodies: Query<
        (Entity, &VoxelBody, &Transform, Option<&Ship>),
        (
            Or<(With<Insides>, With<Ship>)>,
            Without<AimBox>,
            Without<PlaceBox>,
            Without<TwinBox>,
        ),
    >,
    mut twins: Query<
        (&mut Transform, &mut Visibility),
        (With<TwinBox>, Without<AimBox>, Without<PlaceBox>),
    >,
    mut aims: Query<(&mut Transform, &mut Visibility), (With<AimBox>, Without<PlaceBox>)>,
    mut places: Query<
        (
            &mut Transform,
            &mut Visibility,
            &MeshMaterial3d<StandardMaterial>,
        ),
        With<PlaceBox>,
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (Ok((mut aim, mut aim_seen)), Ok((mut place, mut place_seen, material))) =
        (aims.single_mut(), places.single_mut())
    else {
        return;
    };
    // In the frame the player stands in.
    if compas.active
        && let Ok((_, frame)) = players.single()
    {
        for (entity, parent) in &boxes {
            if parent.parent() != frame.parent() {
                commands.entity(entity).insert(ChildOf(frame.parent()));
            }
        }
    }
    let target = compas
        .target
        .filter(|_| compas.active)
        .and_then(|t| Some((t, bodies.get(t.body).ok()?)));
    let mut twin = None;
    if let (None, Some(point), true, Ok((footing, _)), Some(ships)) = (
        &target,
        compas.ground,
        compas.active,
        players.single(),
        &ships,
    ) {
        // On the ground: where the voxel would stand.
        let found = base_for(
            over(point, compas.grain),
            footing.frame,
            bodies.iter().filter_map(|(e, b, t, s)| Some((e, b, t, s?))),
        );
        let size = ships.voxel();
        *place = match found.and_then(|(e, _, cell)| Some((bodies.get(e).ok()?, cell))) {
            Some(((_, body, at, _), cell)) => {
                let piece = Piece::at(cell, IVec3::Y, compas.size(&body.grid));
                let (middle, side) = piece.placed(&body.grid);
                Transform {
                    translation: at.transform_point(middle),
                    rotation: at.rotation,
                    scale: Vec3::splat(side * 0.95),
                }
            }
            None => Transform::from_translation(point + Vec3::Y * size * 0.5)
                .with_scale(Vec3::splat(size * 0.95)),
        };
        place_seen.set_if_neq(Visibility::Inherited);
        aim_seen.set_if_neq(Visibility::Hidden);
        let [r, g, b, _] = ships.color(compas.paint);
        if let Some(mut m) = materials.get_mut(&material.0) {
            m.base_color = Color::linear_rgba(r.min(1.0), g.min(1.0), b.min(1.0), 0.6);
        }
        return;
    }
    match target {
        Some((aimed, (_, body, at, _))) => {
            let grid = &body.grid;
            let boxed = |piece: Piece, size: f32| {
                let (middle, side) = piece.placed(grid);
                Transform {
                    translation: at.transform_point(middle),
                    rotation: at.rotation,
                    scale: Vec3::splat(side * size),
                }
            };
            *aim = boxed(aimed.taken(grid, compas.grain), 1.06);
            aim_seen.set_if_neq(Visibility::Inherited);
            // The box between two corners, of cells; and the same on the other side.
            let between = |a: IVec3, b: IVec3| {
                let (low, size) = (a.min(b).as_vec3(), ((a - b).abs() + 1).as_vec3());
                let middle = grid.origin + (low + size / 2.0) * grid.scale;
                Transform {
                    translation: at.transform_point(middle),
                    rotation: at.rotation,
                    scale: size * grid.scale * 1.02,
                }
            };
            let across = |c: IVec3| c.with_x(-c.x);
            let ship = bodies.get(aimed.body).ok().and_then(|(_, _, _, s)| s);
            let both = compas.mirror && ship.is_some_and(|s| s.base.is_none());
            let corner = compas.corner.filter(|(body, ..)| *body == aimed.body);
            if both {
                twin = Some(match corner {
                    Some((_, a, fills)) => between(across(a), across(corner_of(&aimed, fills))),
                    None if aimed.normal != IVec3::ZERO => {
                        boxed(aimed.set(compas.size(grid)).mirrored(), 0.9)
                    }
                    None => boxed(aimed.taken(grid, compas.grain).mirrored(), 1.06),
                });
            }
            if let Some((_, a, fills)) = corner {
                *place = between(a, corner_of(&aimed, fills));
                place_seen.set_if_neq(Visibility::Inherited);
                let [r, g, b, _] = if fills {
                    grid.color(compas.paint)
                } else {
                    [1.0, 0.35, 0.25, 1.0]
                };
                if let Some(mut m) = materials.get_mut(&material.0) {
                    m.base_color = Color::linear_rgba(r.min(1.0), g.min(1.0), b.min(1.0), 0.5);
                }
            } else if aimed.normal != IVec3::ZERO {
                *place = boxed(aimed.set(compas.size(grid)), 0.9);
                place_seen.set_if_neq(Visibility::Inherited);
                let [r, g, b, _] = grid.color(compas.paint);
                if let Some(mut m) = materials.get_mut(&material.0) {
                    m.base_color = Color::linear_rgba(r.min(1.0), g.min(1.0), b.min(1.0), 0.6);
                }
            } else {
                place_seen.set_if_neq(Visibility::Hidden);
            }
        }
        None => {
            aim_seen.set_if_neq(Visibility::Hidden);
            place_seen.set_if_neq(Visibility::Hidden);
        }
    }
    if let Ok((mut there, mut seen)) = twins.single_mut() {
        seen.set_if_neq(if twin.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if let Some(twin) = twin {
            *there = twin;
        }
    }
}

#[derive(Component)]
struct BuildHud;
/// The size of what it sets.
#[derive(Component)]
struct SizeWords;

fn spawn_hud(mut commands: Commands, icons: Res<crate::ui::Icons>) {
    use crate::ui::{self, BRIGHT, WARM};
    // The aim, in the middle: a fine cross, open at its centre.
    commands
        .spawn((
            InGame,
            BuildHud,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(50.0),
                ..default()
            },
        ))
        .with_children(|aim| {
            for (x, y, w, h) in [
                (-13.0, -1.0, 8.0, 2.0),
                (5.0, -1.0, 8.0, 2.0),
                (-1.0, -13.0, 2.0, 8.0),
                (-1.0, 5.0, 2.0, 8.0),
            ] {
                aim.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(x),
                        top: Val::Px(y),
                        width: Val::Px(w),
                        height: Val::Px(h),
                        ..default()
                    },
                    BackgroundColor(BRIGHT),
                ));
            }
        });
    // At the top: the mode. (The paint in hand is on the belt, the keys on the card of the keys.)
    commands.spawn((
        InGame,
        BuildHud,
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Px(16.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(13.0),
                ..ui::panel(UiRect::axes(Val::Px(16.0), Val::Px(9.0)))
            },
            ui::paper(WARM),
            children![
                ui::icon(&icons, ui::Icon::Build, 28.0, WARM),
                (
                    Node {
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    children![
                        ui::kicker(t("BUILDING", "CONSTRUCTION"), WARM),
                        ui::label(t("The Compass", "Le Compas"), 16.0, 700, BRIGHT),
                    ],
                ),
                (
                    Node {
                        flex_direction: FlexDirection::Column,
                        min_width: Val::Px(74.0),
                        ..default()
                    },
                    crate::tips::Tip::new(
                        t("Size of the voxels", "Taille des voxels"),
                        t(
                            "What the Compass sets or takes off, from a metre down to the finest this server allows. With Shift, larger.",
                            "Ce que le Compas pose ou enlève, d'un mètre au plus fin que permet ce serveur. Avec Maj, plus grand.",
                        ),
                    )
                    .key("R"),
                    children![
                        ui::kicker(t("SIZE", "TAILLE"), WARM),
                        (SizeWords, ui::label("", 16.0, 700, BRIGHT)),
                    ],
                ),
                ui::key("R"),
                tool_words(
                    Tool::Mirror,
                    "X",
                    crate::tips::Tip::new(
                        t("Both sides", "Les deux côtés"),
                        t(
                            "On a ship, what is done on one side is done on the other at once.",
                            "Sur un vaisseau, ce qu'on fait d'un côté se fait aussi de l'autre.",
                        ),
                    ),
                ),
                tool_words(
                    Tool::Volume,
                    "G",
                    crate::tips::Tip::new(
                        t("Whole volumes", "Volumes entiers"),
                        t(
                            "A click on each of two corners fills, or takes off, all that is between them.",
                            "Un clic à chacun des deux coins remplit, ou enlève, tout ce qui est entre eux.",
                        ),
                    ),
                ),
            ],
        )],
    ));
}

/// The ways of working that go on and off.
#[derive(Component, Clone, Copy, PartialEq)]
enum Tool {
    Mirror,
    Volume,
}

fn tool_words(tool: Tool, key: &'static str, tip: crate::tips::Tip) -> impl Bundle {
    use crate::ui::{self, SOFT};
    let words = match tool {
        Tool::Mirror => t("Both sides", "Miroir"),
        Tool::Volume => "Volume",
    };
    (
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            ..default()
        },
        tip.key(key),
        children![(tool, ui::label(words, 14.0, 700, SOFT)), ui::key(key)],
    )
}

fn show_hud(
    compas: Res<Compas>,
    mut huds: Query<&mut Visibility, With<BuildHud>>,
    mut sizes: Query<&mut Text, With<SizeWords>>,
    mut tools: Query<(&Tool, &mut TextColor)>,
) {
    for (tool, mut color) in &mut tools {
        let on = match tool {
            Tool::Mirror => compas.mirror,
            Tool::Volume => compas.volume,
        };
        color.set_if_neq(TextColor(if on { crate::ui::GO } else { crate::ui::FAINT }));
    }
    for mut text in &mut sizes {
        // (An active block is no larger than a cell: what is set, not what is taken.)
        let grain = match Kind::of(compas.paint) {
            Some(kind) if kind.may_be_small() => compas.grain.max(0),
            Some(_) => 0,
            None => compas.grain,
        };
        let words = brush::words(grain);
        if text.0 != words {
            text.0 = words;
        }
    }
    let wanted = if compas.active {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut huds {
        visibility.set_if_neq(wanted);
    }
}
