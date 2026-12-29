//! Digging from a ship: over an asteroid or a comet its laser, held, bites into the ground it is
//! turned to ([`Tool::Ship`]), in the same rock as one digs on foot.

use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;
use mmo_protocol::ClientMessage;
use mmo_protocol::dig::{Stroke, Tool};
use mmo_protocol::minerals::Mineral;
use mmo_protocol::nav::{Body, Frame, Site, conjugate, rotate};
use mmo_protocol::orbit;
use mmo_protocol::terrain::Terrain;

use super::Digs;
use crate::Session;
use crate::net::Connection;
use crate::player::Mouse;
use crate::ship::{Helm, Helmed, Ship};
use crate::space::{Cosmos, dvec};
use crate::terrain::Covered;

/// A ship this high over the ground (metres) sees what is dug of it.
const SEEN: f64 = 320.0;
/// One flies this far over a world before its ground is placed about another point.
const ABOUT: f64 = 900.0;

/// What the laser of the ship flown is turned to.
#[derive(Resource, Default)]
pub struct Bore {
    /// Where the ground is, in the site's frame, and what is there.
    pub at: Option<(Vec3, Option<Mineral>)>,
    /// The same, for the beam: in the ship's own frame.
    pub beam: Option<Vec3>,
    /// The ground is within reach of a laser turned to it.
    pub near: bool,
    next: f64,
    looked: f64,
}

/// The asteroid or comet a place is over: its beacon, its ground, the way there from its middle
/// (in its own turning frame), and how far from it, metres.
pub struct Over {
    pub planet: usize,
    pub terrain: Terrain,
    pub dir: [f64; 3],
    pub far: f64,
}

impl Over {
    pub fn high(&self) -> f64 {
        self.far - self.terrain.radius - self.terrain.top(self.dir)
    }
}

/// `within`: metres over its highest ground.
pub fn over(cosmos: &Cosmos, frame: Frame, at: Vec3, now: f64, within: f64) -> Option<Over> {
    if !matches!(frame, Frame::Beacon(_) | Frame::Open { .. })
        || cosmos.nav.system_of(frame) != cosmos.shown
    {
        return None;
    }
    let system = cosmos.system();
    if !system.planets.iter().any(|p| Terrain::of(p).small) {
        return None;
    }
    let here = cosmos.nav.world(frame, at.to_array(), now);
    system.planets.iter().enumerate().find_map(|(planet, p)| {
        let terrain = Terrain::of(p);
        if !terrain.small {
            return None;
        }
        let off = orbit::sub(here, system.planet_state(planet, now).position);
        let far = orbit::length(off);
        if far > p.radius + terrain.max_height() + within {
            return None;
        }
        let spin = cosmos
            .nav
            .body_spin(cosmos.shown, Body::Planet(planet), now);
        let dir = rotate(conjugate(spin), orbit::scale(off, 1.0 / far.max(1.0)));
        Some(Over {
            planet,
            terrain,
            dir,
            far,
        })
    })
}

/// Low over an asteroid, which turns in hours and slips by at tens of metres a second, a ship goes
/// round with it: the ground stays under it. Fully up to the first of these heights, metres, and
/// no more over the second.
const CARRIED: (f64, f64) = (600.0, 1_000.0);

/// So low over an asteroid or a comet that ships go round with it: one left there by its pilot
/// would see the ground come at it.
pub fn carried(cosmos: &Cosmos, frame: Frame, at: Vec3, now: f64) -> bool {
    over(cosmos, frame, at, now, CARRIED.1 * 2.0).is_some_and(|o| o.high() < CARRIED.1)
}

/// The ship moved with the ground since `before`; the speed it keeps to there.
pub fn carry(
    cosmos: &Cosmos,
    frame: Frame,
    at: &mut Transform,
    before: f64,
    now: f64,
) -> Option<f32> {
    let over = over(cosmos, frame, at.translation, now, CARRIED.1 * 2.0)?;
    let high = over.high();
    let share = ((CARRIED.1 - high) / (CARRIED.1 - CARRIED.0)).clamp(0.0, 1.0);
    if share <= 0.0 {
        return None;
    }
    if (0.0..1.0).contains(&(now - before)) {
        let body = Body::Planet(over.planet);
        let spin = |t| DQuat::from_array(cosmos.nav.body_spin(cosmos.shown, body, t));
        let turned = DQuat::IDENTITY.slerp(spin(now) * spin(before).inverse(), share);
        let (origin, turn) = cosmos.nav.frame_at(frame, now);
        let (origin, turn) = (dvec(origin), DQuat::from_array(turn));
        let middle = dvec(cosmos.system().planet_state(over.planet, now).position);
        // (The frame's own way out, to the millimetre: not through the star's distance.)
        let middle = turn.inverse() * (middle - origin);
        let turned = turn.inverse() * turned * turn;
        let off = at.translation.as_dvec3() - middle;
        at.translation += (turned * off - off).as_vec3();
        at.rotation = (turned.as_quat() * at.rotation).normalize();
    }
    Some((50.0 + (high - CARRIED.0).max(0.0) * 0.4) as f32)
}

/// The ground under the ship flown: the frame its digging is seen in. `now_in`: the one it was in.
pub fn hovering(cosmos: &Cosmos, over: &Over, now_in: Option<Frame>) -> Option<Frame> {
    let body = cosmos
        .nav
        .beacons_of(cosmos.shown)
        .into_iter()
        .find(|(_, b)| b.anchor.body() == Some(Body::Planet(over.planet)))?
        .0;
    if let Some(frame) = now_in
        && matches!(frame, Frame::Ground { body: b, .. } if b == body)
    {
        let up = Site::new(over.terrain, frame).up();
        if orbit::length(orbit::sub(up, over.dir)) * over.terrain.radius < ABOUT {
            return Some(frame);
        }
    }
    if over.high() > SEEN * 1.5 {
        return None;
    }
    let (face, cell) = over.terrain.cell_of(over.dir);
    Some(Frame::Ground { body, face, cell })
}

/// The first rock met along a way, metres.
fn cast(digs: &Digs, site: &Site, from: Vec3, way: Vec3, reach: f32) -> Option<f32> {
    let mut far = 0.0;
    let mut last = 0.0;
    while far < reach {
        let at = from + way * far;
        let high = at.y - site.height(at.x, at.z);
        // (A mound stands up to three metres over its ground.)
        let met = if high > 4.0 {
            false
        } else {
            digs.solid(site, at)
        };
        if met {
            let (mut a, mut b) = (last, far);
            for _ in 0..6 {
                let middle = f32::midpoint(a, b);
                if digs.solid(site, from + way * middle) {
                    b = middle;
                } else {
                    a = middle;
                }
            }
            return Some(b);
        }
        last = far;
        far += if high > 4.0 {
            ((high - 3.5) * 0.6).max(0.5)
        } else {
            0.4
        };
    }
    None
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn bore(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    buttons: Res<ButtonInput<MouseButton>>,
    mouse: Res<Mouse>,
    connection: Option<Res<Connection>>,
    digs: ResMut<Digs>,
    helm: Res<Helm>,
    mut bore: ResMut<Bore>,
    mut covered: ResMut<Covered>,
    flown: Query<(&Ship, &Transform, &GlobalTransform), With<Helmed>>,
    roots: Query<&GlobalTransform>,
) {
    let digs = digs.into_inner();
    let now = time.elapsed_secs_f64();
    let there = flown
        .single()
        .ok()
        .filter(|(ship, ..)| ship.warp.is_none())
        .and_then(|(ship, at, placed)| {
            let universe = session.universe_time(&time);
            let over = over(&cosmos, ship.frame, at.translation, universe, SEEN)?;
            Some((over, placed))
        });
    let world = digs.world.as_ref();
    let (Some((over, placed)), Some(world)) = (there, world) else {
        if bore.near || bore.at.is_some() || bore.beam.is_some() {
            *bore = Bore::default();
        }
        if covered.from_above.is_some() {
            covered.from_above = None;
        }
        return;
    };
    let Ok(root) = roots.get(world.root) else {
        return;
    };
    let held = (mouse.held && buttons.pressed(MouseButton::Left)) || helm.fire;
    // (Looked for now and then while nothing is fired: it is a long way through the ground's noise.)
    if held || now >= bore.looked {
        bore.looked = now + 0.12;
        let into = root.affine().inverse();
        let nose = Vec3::new(0.0, -0.2, -5.0);
        let from = into.transform_point3(placed.transform_point(nose));
        let way = into
            .transform_vector3(placed.rotation() * Vec3::NEG_Z)
            .normalize_or(Vec3::NEG_Y);
        let reach = Tool::Ship.reach();
        let met = cast(digs, &world.site, from, way, reach);
        let at = met.map(|far| from + way * far);
        bore.at = at.map(|at| {
            let mineral = digs.at(at + way * 0.05).and_then(|(_, _, mineral)| mineral);
            (at, mineral)
        });
        bore.beam = met.map(|far| nose + Vec3::NEG_Z * far);
        bore.near = met.is_some();
        // The ground there is made ready, down to its finest blocks.
        let out = match at {
            Some(at) => world.out_of(at.to_array().map(f64::from)),
            None => orbit::scale(
                over.dir,
                over.terrain.radius + over.terrain.top(over.dir) + 2.0,
            ),
        };
        covered.from_above = Some(DVec3::from_array(out));
        if let Some((plot, ..)) = at.and_then(|at| digs.at(at))
            && !digs.aimed.contains(&plot)
        {
            digs.aimed.clear();
            digs.aimed.insert(plot);
        }
        if held
            && let Some(at) = at
            && now >= bore.next
            && let Some((plot, local, _)) = digs.at(at + way * 0.5)
            && let Some(stroke) = Stroke::new(local, Tool::Ship)
            && let Some(connection) = &connection
        {
            bore.next = now + Tool::Ship.pace();
            connection.send(ClientMessage::Dig { plot, stroke });
        }
    }
}
