//! Going to another player ("Join" on their card): the autopilot's trips put end to end until one
//! is beside them. What to do next is worked out again and again from where both are ([`plan`]):
//! to their world or their station first, then after their ship, or on foot along the deck; they
//! may well move meanwhile. Any stop of the autopilot ends it. The server may forbid it all
//! (`join-players` in its properties).

use bevy::prelude::*;
use mmo_protocol::deck::deck;
use mmo_protocol::nav::{Frame, Nav, Site};
use mmo_protocol::{drive, rules};

use crate::Screen;
use crate::context::Stroll;
use crate::ghost::Ghost;
use crate::lang::t;
use crate::people::{People, There};
use crate::player::{Footing, Player};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::Cosmos;
use crate::station::Deck;
use crate::suit::Suit;
use crate::travel::{Autopilot, Chase, Goal, Leap, Passage, Phase, set_off};

pub struct JoinPlugin;

impl Plugin for JoinPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Join>()
            .add_systems(OnExit(Screen::Playing), |mut join: ResMut<Join>| {
                join.stop()
            })
            .add_systems(
                Update,
                go.after(crate::travel::walk_to_ship)
                    .before(crate::ship::fly)
                    .run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
            );
    }
}

/// Whom one is going to.
#[derive(Resource, Default)]
pub struct Join {
    to: Option<String>,
    doing: Option<Plan>,
    steps: u32,
    looked: f64,
    /// Since when nothing moves one any more.
    idle: Option<f64>,
    waiting: Option<f64>,
}

impl Join {
    pub fn to(&self) -> Option<&str> {
        self.to.as_deref()
    }

    /// What it is about, for a capture to tell.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn plan(&self) -> impl std::fmt::Debug + use<> {
        self.doing
    }

    pub fn start(&mut self, name: &str) {
        *self = Join {
            to: Some(name.to_string()),
            ..default()
        };
    }

    pub fn stop(&mut self) {
        *self = Join::default();
    }
}

/// So many trips at most to someone who keeps moving.
const MOST: u32 = 14;
/// How often it looks where both are, seconds; how long nothing must happen before a trip is over;
/// how long someone on their way somewhere is waited for.
const LOOK: f64 = 0.4;
const OVER: f64 = 0.9;
const PATIENCE: f64 = 90.0;
/// Farther than this on a world, one goes by ship.
const WALK: f32 = 500.0;
/// How near one walks.
const BESIDE: f32 = 1.8;

/// What to do next.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Plan {
    /// They are between two places, or one is.
    Wait,
    /// By the autopilot to a beacon, and down about a place of that world.
    Trip(u32, Option<[f32; 3]>),
    /// Into the station's hangar, down at this point; at the controls, or first to one's ship.
    Hangar([f32; 3], bool),
    /// Out of the ship, here.
    Out,
    /// By ship, after theirs or after them.
    Fly,
    Walk,
    No(Why),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Why {
    /// In open space, by no beacon.
    Adrift,
    /// In the giant station, off the deck, or one is there oneself.
    InCity,
    MeInCity,
}

impl Why {
    fn said(self) -> &'static str {
        match self {
            Why::Adrift => t(
                "is in open space, where the autopilot cannot go",
                "est en plein espace, où le pilote auto ne peut pas aller",
            ),
            Why::InCity => t(
                "is somewhere in the giant station: take a lift",
                "est quelque part dans la station géante : prenez un ascenseur",
            ),
            Why::MeInCity => t(
                "is on the deck: take a lift back there first",
                "est sur le pont : reprenez d'abord un ascenseur",
            ),
        }
    }
}

/// Where one is oneself.
struct Me {
    frame: Frame,
    at: Vec3,
    /// At a ship's controls, and that ship on its way somewhere by itself.
    aboard: bool,
    away: bool,
    /// Out in space, in one's suit.
    afloat: bool,
}

/// How far they are, both on the ground of one world.
fn across(nav: &Nav, me: &Me, them: &There) -> Option<f32> {
    let Frame::Ground { body, .. } = me.frame else {
        return None;
    };
    let site = Site::new(nav.body(body)?.2, me.frame);
    let (at, _) = site.point_of(them.frame, them.at.to_array())?;
    Some(Vec3::from(at).distance(me.at))
}

fn plan(nav: &Nav, me: &Me, them: &There) -> Plan {
    if me.away {
        return Plan::Wait;
    }
    // On their way: where they will be.
    if let Some(to) = them.bound {
        let there = match me.frame {
            Frame::Ground { body, .. } => body == to,
            frame => nav.beacon(to).is_some_and(|b| b.frame(to) == frame),
        };
        return if there {
            Plan::Wait
        } else {
            Plan::Trip(to, None)
        };
    }
    let far = across(nav, me, them);
    if me.frame != them.frame && far.is_none_or(|far| far > WALK) {
        return match them.frame {
            Frame::Station => Plan::Trip(0, None),
            Frame::Beacon(id) => Plan::Trip(id, None),
            Frame::Ground { body, .. } => {
                let up = nav
                    .body(body)
                    .map(|(.., terrain)| Site::new(terrain, them.frame).up().map(|v| v as f32));
                Plan::Trip(body, up)
            }
            Frame::Open { .. } => {
                let there = nav.system_of(them.frame);
                match nav.star_beacon(there) {
                    Some(star) if there != nav.system_of(me.frame) => Plan::Trip(star, None),
                    _ => Plan::No(Why::Adrift),
                }
            }
        };
    }
    match me.frame {
        Frame::Ground { .. } if me.aboard => Plan::Out,
        Frame::Ground { .. } => Plan::Walk,
        Frame::Station => {
            let at = them.at.to_array();
            let on_foot = them.ship.is_none() && !them.afloat;
            if !on_foot && !rules::in_hangar(at) {
                return Plan::Fly;
            }
            if !deck().on_grid(at[0], at[2]) || at[1] > rules::HANGAR_HEIGHT {
                return Plan::No(Why::InCity);
            }
            if !me.aboard && !me.afloat {
                return if deck().on_grid(me.at.x, me.at.z) {
                    Plan::Walk
                } else {
                    Plan::No(Why::MeInCity)
                };
            }
            // By the hangar's mouth, down before its entrance, then out.
            let here = me.at.to_array();
            match way_in(here).last() {
                Some(end) if !(rules::in_hangar(here) && down(me.at, *end)) => {
                    Plan::Hangar(end.to_array(), me.aboard)
                }
                _ => Plan::Out,
            }
        }
        // (Special's platform has a deck too.)
        frame if frame.has_deck() && them.ship.is_none() && !them.afloat => {
            if me.aboard || me.afloat {
                Plan::Fly
            } else {
                Plan::Walk
            }
        }
        _ => Plan::Fly,
    }
}

/// The points of the way into the station's hangar, the last one down before its entrance; none
/// there already.
fn way_in(from: [f32; 3]) -> Vec<Vec3> {
    let mut way = Vec::new();
    let mut at = from;
    while let Some(next) = drive::to_hangar(at).filter(|_| way.len() < 8) {
        way.push(Vec3::from(next));
        at = next;
    }
    way
}

/// Whether a ship in the hangar is as good as down, `end` being the last point of its way.
fn down(at: Vec3, end: Vec3) -> bool {
    at.xz().distance(end.xz()) < 8.0 && at.y - end.y < 6.0
}

/// Whether two plans are the same trip, the one under way going on.
fn goes_on(doing: Plan, wanted: Plan) -> bool {
    match (doing, wanted) {
        (Plan::Trip(a, _), Plan::Trip(b, _)) => a == b,
        (Plan::Hangar(_, a), Plan::Hangar(_, b)) => a == b,
        (a, b) => a == b,
    }
}

type Own<'w, 's> = Query<
    'w,
    's,
    (
        &'static Player,
        &'static Transform,
        &'static Footing,
        Option<&'static ChildOf>,
    ),
>;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn go(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    people: Res<People>,
    cosmos: Res<Cosmos>,
    passage: Res<Passage>,
    deck: Res<Deck>,
    (mut helm, suit, ghost): (Option<ResMut<Helm>>, Res<Suit>, Res<Ghost>),
    mut join: ResMut<Join>,
    mut autopilot: ResMut<Autopilot>,
    mut stroll: ResMut<Stroll>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
    own: Own,
    places: Query<&GlobalTransform>,
    stations: Query<&GlobalTransform, With<crate::station::Station>>,
    ships: Query<&Ship>,
) {
    let Some(name) = join.to.clone() else {
        if let Some(helm) = helm.as_mut().filter(|h| h.berthing()) {
            helm.stop_berthing();
        }
        return;
    };
    let now = time.elapsed_secs_f64();
    let over = |autopilot: &mut Autopilot, join: &mut Join, said: Option<String>| {
        autopilot.again = false;
        join.stop();
        if let Some(said) = said {
            autopilot.notice = Some((said, now + 5.0));
        }
    };
    if keys.just_pressed(KeyCode::KeyX) {
        return over(&mut autopilot, &mut join, None);
    }
    if now - join.looked < LOOK {
        return;
    }
    join.looked = now;
    let Some(them) = people.there(&name) else {
        autopilot.cancel();
        stroll.stop();
        let gone = t("is gone", "est parti");
        return over(&mut autopilot, &mut join, Some(format!("{name} {gone}")));
    };
    if ghost.on {
        autopilot.leap = Some(Leap::Point(them.frame, them.at, 6.0));
        return over(&mut autopilot, &mut join, None);
    }
    let Ok((_, body, footing, under)) = own.single() else {
        return;
    };
    let aboard = helm.as_ref().is_some_and(|h| h.ship.is_some());
    let flying = flown.single().ok().filter(|_| aboard);
    if aboard && flying.is_none() {
        return;
    }
    let me = match flying {
        Some((ship, at)) => Me {
            frame: ship.frame,
            at: at.translation,
            aboard,
            away: ship.warp.is_some() || passage.holds(now),
            afloat: false,
        },
        None => Me {
            frame: footing.frame,
            at: body.translation,
            aboard,
            away: false,
            afloat: suit.on,
        },
    };
    let wanted = plan(&cosmos.nav, &me, them);
    let launching = helm.as_ref().is_some_and(|h| h.launching() > 0);
    let moving = launching
        || helm.as_ref().is_some_and(|h| h.berthing())
        || me.away
        || stroll.moving()
        || autopilot.then.is_some()
        || autopilot.engaged() && !matches!(autopilot.phase, Phase::Contemplate | Phase::Escort)
        || autopilot.on_foot();
    let same = join.doing.is_some_and(|doing| goes_on(doing, wanted));
    if wanted == Plan::Wait {
        let since = *join.waiting.get_or_insert(now);
        if !me.away && now - since > PATIENCE {
            over(&mut autopilot, &mut join, None);
        }
        return;
    }
    join.waiting = None;
    // Sent elsewhere by the player's own hand.
    let elsewhere = match join.doing {
        Some(Plan::Trip(to, _)) => {
            let bound = autopilot.then.map(|(to, _)| to).or(autopilot.target);
            moving && autopilot.engaged() && bound != Some(to)
        }
        Some(Plan::Walk) => stroll.moving() && autopilot.engaged(),
        Some(Plan::Hangar(_, true)) => autopilot.engaged(),
        _ => false,
    };
    if elsewhere {
        return over(&mut autopilot, &mut join, None);
    }
    if same {
        if moving {
            join.idle = None;
            return;
        }
        // At rest: there, or stopped.
        if now - *join.idle.get_or_insert(now) < OVER {
            return;
        }
        let near = match wanted {
            Plan::Walk => 7.0,
            Plan::Fly => 1.3 * beside(&me, &flying, them, &ships) + 20.0,
            _ => 0.0,
        };
        let far = across(&cosmos.nav, &me, them).unwrap_or_else(|| me.at.distance(them.at));
        let said = (far < near).then(|| {
            let with = t("You are with", "Vous avez rejoint");
            format!("{with} {name}")
        });
        return over(&mut autopilot, &mut join, said);
    }
    join.idle = None;
    // (A trip the way of which goes through the hangar or a launch is not broken off there.)
    if launching {
        return;
    }
    // Stopped by hand on the way: what comes next is not begun.
    if let Some(doing) = join.doing
        && !moving
        && !arrived(&cosmos.nav, doing, &me)
    {
        return over(&mut autopilot, &mut join, None);
    }
    if let Some(helm) = helm.as_mut().filter(|h| h.berthing()) {
        helm.stop_berthing();
    }
    join.steps += 1;
    if join.steps > MOST {
        let moves = t(
            "moves too much to be joined",
            "bouge trop pour être rejoint",
        );
        autopilot.cancel();
        return over(&mut autopilot, &mut join, Some(format!("{name} {moves}")));
    }
    join.doing = Some(wanted);
    let stop = beside(&me, &flying, them, &ships);
    match wanted {
        Plan::Wait => {}
        Plan::No(why) => {
            autopilot.cancel();
            over(
                &mut autopilot,
                &mut join,
                Some(format!("{name} {}", why.said())),
            );
        }
        Plan::Trip(to, spot) => {
            stroll.stop();
            autopilot.beside(None);
            autopilot.spot = spot;
            // (On that world already, but far from them: up, and down again nearer.)
            autopilot.again = matches!(me.frame, Frame::Ground { body, .. } if body == to);
            set_off(
                &mut autopilot,
                &cosmos,
                &passage,
                to,
                flying,
                footing.frame,
                now,
            );
        }
        Plan::Hangar(end, _) => {
            if let Some(helm) = helm.as_mut().filter(|_| me.aboard) {
                autopilot.cancel();
                autopilot.target = None;
                helm.berth(me.at, &way_in(me.at.to_array()));
            } else {
                let goal = Goal {
                    frame: Frame::Station,
                    at: end.into(),
                    stop: 4.0,
                    name: name.clone(),
                };
                autopilot.fly_to_on_foot(goal, now);
            }
            autopilot.course = None;
        }
        Plan::Out => {
            autopilot.cancel();
            autopilot.target = None;
            autopilot.phase = Phase::StepOut;
        }
        Plan::Fly => {
            stroll.stop();
            let chase = Chase::new(them.thing(), name.clone(), stop, false);
            if me.aboard {
                autopilot.cancel();
                autopilot.go_after(chase, me.frame, them.at, me.at, 0.0, now);
            } else {
                let goal = Goal {
                    frame: me.frame,
                    at: them.at,
                    stop,
                    name: name.clone(),
                };
                autopilot.fly_to_on_foot(goal, now);
                autopilot.course = None;
                autopilot.chase = Some(chase);
            }
        }
        Plan::Walk => {
            autopilot.cancel();
            let to = crate::context::walked_after(them.thing(), under, &places, &stations);
            let near = match them.ship {
                Some(ship) => ships.get(ship).map_or(6.0, |s| s.extent + 2.0),
                None => BESIDE,
            };
            let on_deck = (me.frame == Frame::Station).then_some(&*deck);
            let begun =
                to.is_some_and(|to| stroll.walk_after(them.thing(), on_deck, me.at, to, near, now));
            if !begun {
                let none = t("No way there on foot", "Aucun chemin à pied jusque-là");
                over(&mut autopilot, &mut join, Some(none.into()));
            }
        }
    }
}

/// How near a ship comes to theirs, or to them, metres.
fn beside(
    me: &Me,
    flying: &Option<(&Ship, &Transform)>,
    them: &There,
    ships: &Query<&Ship>,
) -> f32 {
    let own = flying.map_or(12.0, |(ship, _)| ship.extent);
    let theirs = (them.ship)
        .and_then(|s| ships.get(s).ok())
        .map_or(4.0, |s| s.extent);
    own + theirs + if me.frame.has_deck() { 18.0 } else { 14.0 }
}

/// Whether one is where a step was to lead, now that nothing moves.
fn arrived(nav: &Nav, doing: Plan, me: &Me) -> bool {
    match doing {
        Plan::Trip(to, _) => match me.frame {
            Frame::Ground { body, .. } => body == nav.ground_of(to),
            frame => nav.beacon(to).is_some_and(|b| b.frame(to) == frame),
        },
        Plan::Hangar(end, _) => me.aboard && down(me.at, end.into()),
        Plan::Out => !me.aboard,
        // They moved, or left on their own.
        Plan::Walk | Plan::Fly | Plan::Wait => true,
        Plan::No(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn them(frame: Frame, at: Vec3, ship: bool) -> There {
        There {
            frame,
            at,
            ship: ship.then_some(Entity::PLACEHOLDER),
            ..There::nobody()
        }
    }

    fn me(frame: Frame, at: Vec3, aboard: bool) -> Me {
        Me {
            frame,
            at,
            aboard,
            away: false,
            afloat: false,
        }
    }

    #[test]
    fn the_way_to_someone_follows_from_where_both_are() {
        let nav = Nav::new();
        let deck_at = Vec3::from(rules::boarding_spot([0.0; 3])).with_y(0.0) + Vec3::Z * -90.0;
        assert!(deck().on_grid(deck_at.x, deck_at.z));
        let on_deck = them(Frame::Station, deck_at, false);
        // Both aboard the station: on foot. From space: into the hangar, down, out.
        let walk = plan(&nav, &me(Frame::Station, deck_at, false), &on_deck);
        assert_eq!(walk, Plan::Walk);
        let mut ship = me(Frame::Station, Vec3::new(6.0, 150.0, -1_600.0), true);
        let Plan::Hangar(end, true) = plan(&nav, &ship, &on_deck) else {
            panic!("not to the hangar");
        };
        let way = way_in(ship.at.to_array());
        assert!((2..8).contains(&way.len()), "{way:?}");
        assert_eq!(way.last(), Some(&end.into()));
        ship.at = end.into();
        assert_eq!(plan(&nav, &ship, &on_deck), Plan::Out);
        assert!(rules::in_hangar(ship.at.to_array()));
        // From another place, to the station first.
        let far = plan(&nav, &me(Frame::Beacon(1), Vec3::ZERO, true), &on_deck);
        assert_eq!(far, Plan::Trip(0, None));
        // To someone out there: to their beacon, then after their ship.
        let out = them(Frame::Beacon(3), Vec3::X, true);
        let away = plan(&nav, &me(Frame::Station, deck_at, false), &out);
        assert_eq!(away, Plan::Trip(3, None));
        let near = plan(&nav, &me(Frame::Beacon(3), Vec3::ZERO, true), &out);
        assert_eq!(near, Plan::Fly);
        // On their way, one waits where they are going.
        let bound = There {
            bound: Some(3),
            ..them(Frame::Station, Vec3::ZERO, true)
        };
        let waits = plan(&nav, &me(Frame::Beacon(3), Vec3::ZERO, true), &bound);
        assert_eq!(waits, Plan::Wait);
    }

    #[test]
    fn someone_far_on_a_world_is_landed_beside_and_near_is_walked_to() {
        let nav = Nav::new();
        let (body, _) = (0u32..)
            .zip(&nav.beacons)
            .find(|(id, b)| b.system == mmo_protocol::nav::PROXIMA && nav.landable(*id))
            .unwrap();
        let terrain = || nav.body(body).unwrap().2;
        let ground = |dir: [f64; 3]| {
            let (face, cell) = terrain().cell_of(dir);
            Frame::Ground { body, face, cell }
        };
        let here = ground([0.0, 1.0, 0.0]);
        let beside = Site::new(terrain(), here).frame_under(60.0, 0.0);
        let them_at = |frame| them(frame, Vec3::ZERO, false);
        let walker = me(here, Vec3::ZERO, false);
        assert_eq!(plan(&nav, &walker, &them_at(beside)), Plan::Walk);
        let far = them_at(ground([1.0, 0.2, 0.0]));
        let Plan::Trip(to, Some(up)) = plan(&nav, &walker, &far) else {
            panic!("no trip");
        };
        assert_eq!(to, body);
        assert!(up[0] > 0.9, "{up:?}");
        // Landed near them, at the controls: out first.
        let pilot = me(here, Vec3::ZERO, true);
        assert_eq!(plan(&nav, &pilot, &them_at(here)), Plan::Out);
    }
}
