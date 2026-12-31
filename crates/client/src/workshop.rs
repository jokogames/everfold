//! The shipwright's bench, while one builds: what the ship aimed at is worth in a fight, counted
//! again at each block, and what it lacks; N on a ship of one's own makes a copy of it, over it, in
//! blocks to change ([`mmo_protocol::arms::fitted`] for the one a player was given).

use bevy::prelude::*;
use mmo_protocol::ClientMessage;
use mmo_protocol::arms::{AHEAD, ARMS, Arm, Loadout};
use mmo_protocol::balance::{self, Build, Profile};
use mmo_protocol::logic::{Kind, way_of};
use mmo_protocol::modes::{self, Mode};

use crate::compas::Compas;
use crate::lang::{french, t};
use crate::net::Connection;
use crate::ship::Ship;
use crate::tips::Tip;
use crate::ui::{self, ACCENT, BRIGHT, GO, Gauge, Icon, Icons, SOFT, WARM, icon, kicker, label};
use crate::voxel::VoxelBody;
use crate::{InGame, Screen, Session};

pub struct WorkshopPlugin;

impl Plugin for WorkshopPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Playing), spawn)
            .init_resource::<Bench>()
            .add_systems(
                Update,
                (copy, weigh, show)
                    .chain()
                    .after(crate::compas::act)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// Counts that fill the gauges.
const MUCH_SHIELD: f32 = 2_100.0;
const MUCH_HULL: f32 = 1_800.0;
const MUCH_POWER: f32 = 600.0;

/// What is on the bench: the last ship aimed at.
#[derive(Resource, Default)]
struct Bench {
    ship: Option<Entity>,
    shape: u32,
    of: Option<Loadout>,
    build: Build,
    /// What it costs in survival, said.
    cost: String,
    /// Weapons that do not look ahead: they never shoot.
    aside: u32,
    /// When a copy was last asked for.
    asked: f64,
    changed: bool,
}

/// N on one's own ship.
#[allow(clippy::too_many_arguments)]
fn copy(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    (compas, session): (Res<Compas>, Res<Session>),
    (wallet, mode): (Res<crate::market::Wallet>, Res<crate::ghost::Playing>),
    connection: Option<Res<Connection>>,
    mut autopilot: ResMut<crate::travel::Autopilot>,
    mut bench: ResMut<Bench>,
    ships: Query<&Ship>,
) {
    if !compas.active || !keys.just_pressed(KeyCode::KeyN) {
        return;
    }
    let ship = compas.aimed().and_then(|aim| ships.get(aim.body).ok());
    let own = ship.filter(|s| s.base.is_none() && s.owner == session.name);
    let (Some(ship), Some(connection)) = (own, &connection) else {
        return;
    };
    let now = time.elapsed_secs_f64();
    if now - bench.asked < 2.0 {
        return;
    }
    let survives = mode.0 == Mode::Survival;
    let said = if survives && ship.starter && wallet.0.photons < modes::HULL_PRICE {
        format!(
            "{} {} photons",
            t(
                "A copy of this hull costs",
                "Une copie de cette coque coûte"
            ),
            modes::HULL_PRICE
        )
    } else {
        bench.asked = now;
        connection.send(ClientMessage::CopyShip { ship: ship.id });
        t(
            "A copy of this ship comes out of the yard, right over it",
            "Une copie de ce vaisseau sort du chantier, juste au-dessus",
        )
        .to_string()
    };
    autopilot.notice = Some((said, now + 4.0));
}

/// The ship aimed at, weighed when it changes.
fn weigh(compas: Res<Compas>, mut bench: ResMut<Bench>, ships: Query<(&Ship, &VoxelBody)>) {
    if !compas.active {
        if bench.ship.is_some() {
            bench.ship = None;
            bench.changed = true;
        }
        return;
    }
    let aimed = compas.aimed().map(|aim| aim.body);
    let on = aimed
        .or(bench.ship)
        .and_then(|e| Some((e, ships.get(e).ok()?)));
    let Some((entity, (ship, body))) = on.filter(|(_, (s, _))| s.base.is_none()) else {
        // (Something else is aimed at: the panel goes.)
        if (aimed.is_some() || bench.ship.is_some_and(|e| !ships.contains(e)))
            && bench.ship.take().is_some()
        {
            bench.changed = true;
        }
        return;
    };
    if bench.ship == Some(entity) && bench.shape == body.shape() {
        return;
    }
    let voxels = || body.grid.voxels().map(|(at, v)| (at.to_array(), v));
    bench.of = Some(if ship.starter {
        Loadout::given(ship.design, ship.count.saturating_sub(1))
    } else {
        Loadout::of(voxels())
    });
    bench.build = crate::ship::build_of(ship, body);
    bench.cost = if ship.starter {
        String::new()
    } else {
        let core = body.grid.voxels().filter(|(at, _)| *at != IVec3::ZERO);
        said_cost(core.map(|(_, v)| v))
    };
    bench.aside = voxels()
        .filter(|(_, v)| {
            Kind::of(*v).is_some_and(|k| Arm::of(k).is_some())
                && way_of(*v).is_some_and(|way| way != AHEAD)
        })
        .count() as u32;
    bench.ship = Some(entity);
    bench.shape = body.shape();
    bench.changed = true;
}

/// A price in a line: the raw ore, then the minerals, by the commonest that would do.
fn said_cost(paints: impl Iterator<Item = u8>) -> String {
    let (raw, asks) = balance::price(paints);
    let mut said = format!("{raw} {}", t("raw ore", "minerais bruts"));
    for ask in asks {
        let any: Vec<&str> = ask.any.iter().take(2).map(|g| g.name(french())).collect();
        said += &format!("\n{} {}…", ask.count, any.join(t(" or ", " ou ")));
    }
    said
}

#[derive(Component)]
struct Panel;

#[derive(Component, Clone, Copy, PartialEq)]
enum Line {
    Power,
    Shield,
    Hull,
}

#[derive(Component, Clone, Copy, PartialEq)]
enum Says {
    Name,
    Arms,
    Power,
    Shield,
    Hull,
    /// How it goes ahead, empty and full; how it turns; its energy; what it costs.
    Goes,
    Turns,
    Energy,
    Cost,
    Advice,
    Copy,
}

fn spawn(mut commands: Commands, icons: Res<Icons>) {
    let touch = crate::touch::on();
    commands
        .spawn((
            InGame,
            Panel,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(16.0),
                // (Under the note of the tinted panes.)
                top: Val::Px(if touch { 60.0 } else { 146.0 }),
                width: Val::Px(if touch { 216.0 } else { 264.0 }),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..ui::panel(UiRect::axes(Val::Px(14.0), Val::Px(11.0)))
            },
            ui::paper(ACCENT),
            Tip::new(
                t("What this ship is worth", "Ce que vaut ce vaisseau"),
                t(
                    "Counted again at each block. The blocks of war are in the catalogue (I), under \
                     War.",
                    "Recompté à chaque bloc. Les blocs de guerre sont dans le catalogue (I), à \
                     l'onglet Guerre.",
                ),
            ),
        ))
        .with_children(|card| {
            card.spawn(kicker(t("ON THE BENCH", "SUR L'ÉTABLI"), ACCENT));
            card.spawn((Says::Name, label("", 15.0, 700, BRIGHT)));
            card.spawn((Says::Arms, label("", 12.0, 500, SOFT)));
            let rows = [
                (Line::Power, Says::Power, Icon::Target, WARM),
                (Line::Shield, Says::Shield, Icon::Gate(Kind::Shield), ACCENT),
                (Line::Hull, Says::Hull, Icon::Ship, GO),
            ];
            for (line, says, sign, color) in rows {
                card.spawn(Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(icon(&icons, sign, 16.0, color));
                    ui::gauge(row, line, color, 10);
                    row.spawn((
                        says,
                        label("", 12.0, 600, BRIGHT),
                        TextLayout::no_wrap(),
                    ));
                });
            }
            for says in [Says::Goes, Says::Turns, Says::Energy, Says::Cost] {
                card.spawn((says, label("", 12.0, 500, SOFT)));
            }
            card.spawn((Says::Advice, label("", 12.0, 500, WARM)));
            card.spawn((Says::Copy, label("", 12.0, 500, SOFT)));
        });
}

/// What it lacks most.
fn advice(of: &Loadout, build: &Build, aside: u32) -> &'static str {
    if aside > 0 {
        return t(
            "Some weapons do not look ahead: they will not shoot",
            "Des armes ne regardent pas devant : elles ne tireront pas",
        );
    }
    let full = build.room as f32;
    if build.stops(full) < 16.0 {
        return t(
            "Full, it hardly brakes: thrusters that look ahead would help",
            "Plein, il freine à peine : des propulseurs tournés vers l'avant aideraient",
        );
    }
    if build.ahead(full) < 11.0 {
        return t(
            "Full, it hardly moves: thrusters that look behind would help",
            "Plein, il se traîne : des propulseurs tournés vers l'arrière aideraient",
        );
    }
    if build.turns(0.0)[1] < 0.6 {
        return t(
            "It turns badly: gyroscopes, or a shorter hull",
            "Il tourne mal : des gyroscopes, ou une coque plus courte",
        );
    }
    // (A freighter needs no weapon: it needs an escort.)
    if !of.is_armed() && Profile::of(build, of) == Profile::Freighter {
        return t(
            "Ready to carry: an escort would not hurt",
            "Prêt à transporter : une escorte ne serait pas de trop",
        );
    }
    if !of.is_armed() {
        return t(
            "No weapon: a cannon ahead would do for a start",
            "Aucune arme : un canon à l'avant suffit pour commencer",
        );
    }
    if of.lasts().is_some_and(|s| s < 8.0) {
        return t(
            "Its weapons soon run dry: a reactor would feed them",
            "Ses armes s'épuisent vite : un réacteur les nourrirait",
        );
    }
    if of.shield < of.hull * 0.5 {
        return t(
            "A shield generator would spare its hull",
            "Un générateur de bouclier épargnerait sa coque",
        );
    }
    t("Ready for the front", "Prêt pour le front")
}

fn show(
    mut bench: ResMut<Bench>,
    help: Res<crate::hud::Help>,
    (session, mode): (Res<Session>, Res<crate::ghost::Playing>),
    ships: Query<&Ship>,
    mut panels: Query<&mut Visibility, With<Panel>>,
    mut gauges: Query<(&Line, &mut Gauge)>,
    mut texts: Query<(&Says, &mut Text)>,
) {
    let ship = bench.ship.and_then(|e| ships.get(e).ok());
    let Ok(mut seen) = panels.single_mut() else {
        return;
    };
    // (The card of the keys, open, lies where it is.)
    seen.set_if_neq(ui::shown(ship.is_some() && !help.is_open()));
    if !std::mem::take(&mut bench.changed) {
        return;
    }
    let (Some(ship), Some(of)) = (ship, &bench.of) else {
        return;
    };
    for (line, mut gauge) in &mut gauges {
        let (share, color) = match line {
            Line::Power => (of.strength() / MUCH_POWER, WARM),
            Line::Shield => (of.shield / MUCH_SHIELD, ACCENT),
            Line::Hull => (of.hull / MUCH_HULL, GO),
        };
        Gauge::show(&mut gauge, share.min(1.0), color);
    }
    let arms: Vec<String> = ARMS
        .iter()
        .filter(|arm| of.has(**arm) > 0)
        .map(|arm| format!("{} ×{}", arm.name(french()), of.has(*arm)))
        .collect();
    let lasts = match of.lasts() {
        Some(s) => format!("  ·  {} {s:.0} s", t("lasts", "tient")),
        None => String::new(),
    };
    let own = ship.owner == session.name;
    let build = &bench.build;
    let full = build.room as f32;
    let profile = Profile::of(build, of).name(french());
    for (says, mut text) in &mut texts {
        let said = match says {
            Says::Name => {
                let blocks = match ship.count {
                    1 => t("block", "bloc"),
                    _ => t("blocks", "blocs"),
                };
                format!("{profile}  ·  {} {blocks}", ship.count)
            }
            Says::Goes => format!(
                "{} {:.0} m/s²  ·  {} {:.0}  ·  {} {:.0}",
                t("Ahead", "Poussée"),
                build.ahead(0.0),
                t("full", "plein"),
                build.ahead(full),
                t("brakes", "freins"),
                build.stops(full),
            ),
            Says::Turns => format!(
                "{} {:.0}°/s  ·  {} {}",
                t("Turns", "Rotation"),
                build.turns(0.0)[1].to_degrees(),
                t("hold", "soute"),
                build.room,
            ),
            Says::Energy => format!(
                "{} {:.0}  ·  +{:.0} /s{lasts}",
                t("Energy", "Énergie"),
                of.energy,
                of.charge
            ),
            Says::Cost => bench.cost.clone(),
            Says::Arms if arms.is_empty() => t("No weapon", "Aucune arme").to_string(),
            Says::Arms => arms.join("  ·  "),
            Says::Power => format!("{:.0} /s", of.strength()),
            Says::Shield => format!("{:.0}", of.shield),
            Says::Hull => format!("{:.0}", of.hull),
            Says::Advice => advice(of, build, bench.aside).to_string(),
            Says::Copy if own => {
                let copy = t("N: a copy of it to change", "N : une copie à modifier");
                if mode.0 == Mode::Survival && ship.starter {
                    format!("{copy}  ·  {} photons", modes::HULL_PRICE)
                } else {
                    copy.to_string()
                }
            }
            Says::Copy => String::new(),
        };
        ui::set_text(&mut text, &said);
    }
}
