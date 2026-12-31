//! The trading posts and the auctions ([`mmo_protocol::market`]): what they look like, and the
//! panel where one trades. On foot at a counter (E), or from one's ship near a post (T): what one
//! has is sold and bought at the price of that star, which is another's elsewhere; and lots are
//! offered to everyone, or taken.
//!
//! Also the seed one was given, sown on the ground of a world (E).

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use mmo_protocol::market::{self, Deal, GOODS, Good, Lot, Purse};
use mmo_protocol::nav::{self, Frame, Nav, Site};
use mmo_protocol::{ClientMessage, Mode, ServerMessage, quests};

use crate::ghost::{Ghost, Playing};
use crate::hud::{Toast, Toasts};
use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{Footing, Player};
use crate::ship::{Helm, Helmed, Ore, Ship};
use crate::space::Cosmos;
use crate::station::Station;
use crate::station::futurist::Paints;
use crate::system::Frames;
use crate::tips::Tip;
use crate::ui::{self, ACCENT, BRIGHT, GO, Icon, Icons, Lights, SOFT, WARM};
use crate::voxel::{Finish, Grid, MeshQueue, Solid, Voxel, hash};
use crate::{InGame, Screen, Session};

pub struct MarketPlugin;

impl Plugin for MarketPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wallet>()
            .init_resource::<MarketNews>()
            .init_resource::<Counter>()
            .init_resource::<Stalls>()
            .init_resource::<Seed>()
            .add_systems(OnEnter(Screen::Playing), (start, spawn_hints))
            .add_systems(
                Update,
                (hear, reach, sow, press, look, show_hints, build, scroll)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                Update,
                (settle, dress, spin).run_if(in_state(Screen::Playing)),
            );
    }
}

/// What the player has.
#[derive(Resource, Default)]
pub struct Wallet(pub Purse);

/// What the server said of money and trade, waiting to be read.
#[derive(Resource, Default)]
pub struct MarketNews(pub Vec<ServerMessage>);

/// So many at once.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Amount {
    #[default]
    One,
    Ten,
    Hundred,
    All,
}

const AMOUNTS: [Amount; 4] = [Amount::One, Amount::Ten, Amount::Hundred, Amount::All];

impl Amount {
    fn name(self) -> &'static str {
        match self {
            Amount::One => "1",
            Amount::Ten => "10",
            Amount::Hundred => "100",
            Amount::All => t("All", "Tout"),
        }
    }

    /// Of what one has `has` of: at most that.
    fn of(self, has: u64) -> u64 {
        match self {
            Amount::One => 1,
            Amount::Ten => 10,
            Amount::Hundred => 100,
            Amount::All => has.max(1),
        }
    }
}

/// So many of a good bought: as many as there is room and money for, when all are asked.
fn to_buy(amount: Amount, system: usize, good: Good, purse: &Purse, now: f64) -> u64 {
    if amount != Amount::All {
        return amount.of(0);
    }
    let room = good.most().saturating_sub(purse.has(good));
    let each = market::asked(system, good, now);
    let mut count = room.min((purse.photons as f64 / each).floor() as u64);
    while count > 0 && market::bought_for(system, good, count, now) > purse.photons {
        count -= 1;
    }
    count.max(1)
}

/// What a lot is offered at to begin with, and by how much one press changes it.
const SHARES: [f64; 13] = [
    0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2, 1.35, 1.5, 2.0, 3.0,
];

/// The market one is at, and its panel.
#[derive(Resource)]
pub struct Counter {
    pub open: bool,
    /// The system whose market is within reach.
    at: Option<usize>,
    flying: bool,
    auctions: bool,
    amount: Amount,
    /// What is offered: its good, and at which of the shares of its worth.
    good: Good,
    share: usize,
    lots: Vec<Lot>,
    asked: f64,
    /// Something was asked, whose answer is waited for.
    waits: bool,
    said: Option<(&'static str, f64)>,
    built: Option<Built>,
    scrolled: f32,
}

impl Default for Counter {
    fn default() -> Self {
        Counter {
            open: false,
            at: None,
            flying: false,
            auctions: false,
            amount: Amount::Ten,
            good: Good::Ore,
            share: 6,
            lots: Vec::new(),
            asked: f64::NEG_INFINITY,
            waits: false,
            said: None,
            built: None,
            scrolled: 0.0,
        }
    }
}

impl Counter {
    /// Opened by a capture, once one is within reach.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn show(&mut self, auctions: bool) -> bool {
        self.auctions = auctions;
        self.open = self.at.is_some();
        self.open
    }
}

/// What the panel was last made for.
#[derive(PartialEq, Clone)]
struct Built {
    system: usize,
    auctions: bool,
    amount: Amount,
    good: Good,
    share: usize,
    lots: Vec<Lot>,
    purse: Purse,
    hold: u32,
    pays: bool,
    said: Option<&'static str>,
    tick: i64,
}

fn start(
    session: Res<Session>,
    mut wallet: ResMut<Wallet>,
    mut news: ResMut<MarketNews>,
    mut counter: ResMut<Counter>,
    mut stalls: ResMut<Stalls>,
) {
    wallet.0 = session.welcome.purse.clone();
    news.0.clear();
    *counter = Counter::default();
    *stalls = Stalls::default();
}

fn hear(
    time: Res<Time>,
    session: Res<Session>,
    mut news: ResMut<MarketNews>,
    mut wallet: ResMut<Wallet>,
    mut ore: ResMut<Ore>,
    mut counter: ResMut<Counter>,
    mut toasts: ResMut<Toasts>,
) {
    if news.0.is_empty() {
        return;
    }
    let now = time.elapsed_secs_f64();
    for message in std::mem::take(&mut news.0) {
        match message {
            ServerMessage::Purse { purse } => {
                ore.0 = purse.ore;
                wallet.0 = purse;
            }
            ServerMessage::Market { lots, done } => {
                counter.lots = lots;
                if std::mem::take(&mut counter.waits) && !done {
                    counter.said = Some((
                        t("That could not be done", "Cela n'a pas pu se faire"),
                        now + 3.0,
                    ));
                }
            }
            ServerMessage::Sold { lot, purse } => {
                counter.lots.retain(|l| l.id != lot.id);
                if lot.seller == session.name {
                    ore.0 = purse.ore;
                    wallet.0 = purse;
                    toasts.say(Toast {
                        icon: Icon::Coin,
                        kicker: t("LOT SOLD", "LOT VENDU"),
                        title: format!(
                            "{} × {}  ·  +{} photons",
                            lot.count,
                            lot.good.name(french()),
                            lot.price
                        ),
                        color: WARM,
                    });
                }
            }
            _ => {}
        }
    }
}

/// Which market is within reach, and its key.
#[allow(clippy::too_many_arguments)]
fn reach(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    cosmos: Res<Cosmos>,
    (ghost, suit): (Res<Ghost>, Res<crate::suit::Suit>),
    helm: Res<Helm>,
    compas: Option<Res<crate::compas::Compas>>,
    typing: Res<crate::typing::Typing>,
    mut counter: ResMut<Counter>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
    walkers: Query<(&Footing, &Transform), With<Player>>,
) {
    let flying = helm.ship.is_some();
    let place = if ghost.on || suit.on || compas.is_some_and(|c| c.active) {
        None
    } else if flying {
        flown
            .single()
            .ok()
            .filter(|(s, _)| s.warp.is_none())
            .map(|(s, at)| (s.frame, at.translation))
    } else {
        walkers
            .single()
            .ok()
            .map(|(f, at)| (f.frame, at.translation))
    };
    let at =
        place.and_then(|(frame, at)| market::market_at(&cosmos.nav, frame, at.to_array(), flying));
    if counter.at != at || counter.flying != flying {
        counter.at = at;
        counter.flying = flying;
    }
    if at.is_none() {
        if counter.open {
            counter.open = false;
        }
        return;
    }
    let key = if flying { KeyCode::KeyT } else { KeyCode::KeyE };
    if keys.just_pressed(key) && typing.0.is_none() {
        counter.open = !counter.open;
        counter.asked = f64::NEG_INFINITY;
        counter.scrolled = 0.0;
        counter.said = None;
    }
    if counter
        .said
        .is_some_and(|(_, until)| time.elapsed_secs_f64() > until)
    {
        counter.said = None;
    }
}

/// The auctions asked for again now and then, while one looks at them.
fn look(time: Res<Time>, connection: Option<Res<Connection>>, mut counter: ResMut<Counter>) {
    let now = time.elapsed_secs_f64();
    if !counter.open || now - counter.asked < 3.0 {
        return;
    }
    counter.asked = now;
    if let Some(connection) = connection {
        connection.send(ClientMessage::Deal { deal: Deal::Look });
    }
}

// ---- The panel ----

#[derive(Component)]
struct Root;
#[derive(Component)]
struct List;

#[derive(Component, Clone, Copy, PartialEq, Debug)]
enum Does {
    Shut,
    Tab(bool),
    Amount(Amount),
    Sell(Good, u64),
    Buy(Good, u64),
    Unload,
    NextGood,
    Cheaper,
    Dearer,
    Offer(u64, u64),
    Take(u64),
    Withdraw(u64),
}

fn press(
    pressed: Query<(&Interaction, &Does), Changed<Interaction>>,
    connection: Option<Res<Connection>>,
    mut counter: ResMut<Counter>,
    flown: Query<&Ship, With<Helmed>>,
) {
    let Some((_, does)) = pressed.iter().find(|(i, _)| **i == Interaction::Pressed) else {
        return;
    };
    let mut deal = None;
    match *does {
        Does::Shut => counter.open = false,
        Does::Tab(auctions) => {
            counter.auctions = auctions;
            counter.scrolled = 0.0;
        }
        Does::Amount(amount) => counter.amount = amount,
        Does::Sell(good, count) => deal = Some(Deal::Sell { good, count }),
        Does::Buy(good, count) => deal = Some(Deal::Buy { good, count }),
        Does::Unload => {
            if let (Some(connection), Ok(ship)) = (&connection, flown.single()) {
                connection.send(ClientMessage::Unload { ship: ship.id });
            }
        }
        Does::NextGood => {
            let i = GOODS.iter().position(|g| *g == counter.good).unwrap_or(0);
            counter.good = GOODS[(i + 1) % GOODS.len()];
        }
        Does::Cheaper => counter.share = counter.share.saturating_sub(1),
        Does::Dearer => counter.share = (counter.share + 1).min(SHARES.len() - 1),
        Does::Offer(count, price) => {
            let good = counter.good;
            deal = Some(Deal::Offer { good, count, price });
        }
        Does::Take(lot) => deal = Some(Deal::Take { lot }),
        Does::Withdraw(lot) => deal = Some(Deal::Withdraw { lot }),
    }
    if let (Some(deal), Some(connection)) = (deal, &connection) {
        counter.waits = true;
        connection.send(ClientMessage::Deal { deal });
    }
}

/// A button: its words, and whether it does anything now.
/// What is said of a button pointed at: what it does, or why it does nothing now.
fn tip_of(does: Does, can: bool) -> Tip {
    let (title, text) = match does {
        Does::Tab(false) => (
            t("Market", "Marché"),
            t(
                "Sold to the post and bought from it at once, at the price of this star.",
                "On vend au comptoir et on lui achète tout de suite, au prix de cette étoile.",
            ),
        ),
        Does::Tab(true) => (
            t("Auctions", "Enchères"),
            t(
                "Between players: one sets one's own price, and is paid when someone takes the \
                 lot, even while away.",
                "Entre joueurs : chacun fixe son prix, et touche ses photons quand quelqu'un prend \
                 le lot, même absent.",
            ),
        ),
        Does::Unload => (
            t("Unload", "Décharger"),
            t(
                "The ore of your ship's hold becomes yours, to sell or to build with.",
                "Le minerai de la soute devient le vôtre, à vendre ou pour construire.",
            ),
        ),
        Does::Amount(_) => (
            t("How many at a time", "Combien à la fois"),
            t(
                "For each sale, each purchase and each lot.",
                "Pour chaque vente, chaque achat et chaque lot.",
            ),
        ),
        Does::Sell(..) if can => (
            t("Sell", "Vendre"),
            t(
                "What you get is after the +. Another star may give more.",
                "Ce que vous touchez est après le +. Une autre étoile donne peut-être plus.",
            ),
        ),
        Does::Sell(..) => (
            t("Not now", "Pas maintenant"),
            t(
                "You do not have that many, or you are playing in creative.",
                "Vous n'en avez pas autant, ou vous jouez en créatif.",
            ),
        ),
        Does::Buy(..) if can => (
            t("Buy", "Acheter"),
            t(
                "What you pay is after the −: a little more than the post gives for it.",
                "Ce que vous payez est après le − : un peu plus que ce que le comptoir en donne.",
            ),
        ),
        Does::Buy(..) | Does::Take(_) if !can => (
            t("Not now", "Pas maintenant"),
            t(
                "Not enough photons, no room for more, or you are playing in creative.",
                "Pas assez de photons, plus de place, ou vous jouez en créatif.",
            ),
        ),
        Does::NextGood => (
            t("What to sell", "Quoi vendre"),
            t(
                "Press for the next good.",
                "Appuyez pour la matière suivante.",
            ),
        ),
        Does::Cheaper | Does::Dearer => (
            t("Your price", "Votre prix"),
            t(
                "In photons, for the whole lot. Cheaper goes faster.",
                "En photons, pour tout le lot. Moins cher part plus vite.",
            ),
        ),
        Does::Offer(..) if can => (
            t("Put up for sale", "Mettre en vente"),
            t(
                "The lot leaves your stock until someone takes it, or you take it back. Every \
                 post shows it.",
                "Le lot quitte vos réserves jusqu'à ce que quelqu'un le prenne, ou que vous le \
                 retiriez. Tous les comptoirs l'affichent.",
            ),
        ),
        Does::Offer(..) => (
            t("Not now", "Pas maintenant"),
            t(
                "You do not have that many, or you are playing in creative.",
                "Vous n'en avez pas autant, ou vous jouez en créatif.",
            ),
        ),
        Does::Withdraw(_) => (
            t("Take back", "Retirer"),
            t(
                "The lot is no longer for sale and comes back to you whole.",
                "Le lot n'est plus en vente et vous revient en entier.",
            ),
        ),
        Does::Take(_) => (
            t("Buy the lot", "Acheter le lot"),
            t(
                "All of it, at the price asked, paid to its seller.",
                "En entier, au prix demandé, versé à qui le vend.",
            ),
        ),
        _ => ("", ""),
    };
    Tip::new(title, text)
}

/// Where a good is found.
fn tip_of_good(good: Good) -> Tip {
    let text = if good == Good::Ore {
        t(
            "Mined with the ship's laser in the asteroids, and what one builds with. The number \
             in gold is the price of one.",
            "Se mine au laser du vaisseau dans les astéroïdes, et sert à construire. Le nombre \
             doré est le prix d'une unité.",
        )
    } else {
        t(
            "Dug on foot, with a pick or a hand laser (U): in the veins of the worlds, richer the \
             deeper, and in their caves. The number in gold is the price of one.",
            "Se creuse à pied, à la pioche ou au laser à main (U) : dans les veines des mondes, plus \
             riches en profondeur, et dans leurs grottes. Le nombre doré est le prix d'une unité.",
        )
    };
    Tip::new(good.name(french()), text)
}

fn button(does: Does, words: String, wide: f32, color: Color, can: bool) -> impl Bundle {
    // (What is picked is in the accent's colour.)
    let rest = match can {
        true if color == ACCENT => ui::ON,
        true => ui::REST,
        false => Color::NONE,
    };
    let ink = if can { color } else { SOFT.with_alpha(0.45) };
    (
        Node {
            min_width: Val::Px(wide),
            height: ui::by(28.0, 34.0),
            padding: UiRect::horizontal(Val::Px(9.0)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: ui::corners(9.0),
            flex_shrink: 0.0,
            ..default()
        },
        Lights(rest, if can { ui::LIT } else { Color::NONE }),
        BackgroundColor(rest),
        BorderColor::all(ink.with_alpha(0.3)),
        Pressable(does, can),
        tip_of(does, can),
        children![(Pickable::IGNORE, ui::label(words, 13.0, 600, ink))],
    )
}

/// What a button does, given to it once it is there ([`arm`]): one that cannot be pressed is none.
#[derive(Component)]
struct Pressable(Does, bool);

fn row(gap: f32) -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(gap),
        flex_shrink: 0.0,
        ..default()
    }
}

/// So much money: the coin, the number.
fn photons(line: &mut ChildSpawnerCommands, icons: &Icons, count: impl Into<String>, size: f32) {
    line.spawn(ui::icon(icons, Icon::Coin, size + 2.0, WARM));
    line.spawn(ui::label(count, size, 700, WARM));
}

fn dot(good: Good) -> impl Bundle {
    let [r, g, b] = good.color();
    let most = r.max(g).max(b).max(0.05);
    (
        Pickable::IGNORE,
        Node {
            width: Val::Px(11.0),
            height: Val::Px(11.0),
            border_radius: BorderRadius::MAX,
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(Color::linear_rgb(
            r / most * 0.8,
            g / most * 0.8,
            b / most * 0.8,
        )),
    )
}

#[allow(clippy::too_many_arguments)]
fn build(
    mut commands: Commands,
    time: Res<Time>,
    (session, playing): (Res<Session>, Res<Playing>),
    icons: Res<Icons>,
    cosmos: Res<Cosmos>,
    wallet: Res<Wallet>,
    mut counter: ResMut<Counter>,
    flown: Query<&Ship, With<Helmed>>,
    roots: Query<Entity, With<Root>>,
) {
    let system = counter.at.filter(|_| counter.open);
    let Some(system) = system else {
        if counter.built.take().is_some() || !roots.is_empty() {
            for root in &roots {
                commands.entity(root).despawn();
            }
        }
        return;
    };
    let now = session.universe_time(&time);
    let hold = flown.single().map_or(0, |s| s.hold);
    let wanted = Built {
        system,
        auctions: counter.auctions,
        amount: counter.amount,
        good: counter.good,
        share: counter.share,
        lots: counter.lots.clone(),
        purse: wallet.0.clone(),
        hold,
        pays: playing.0 == Mode::Survival,
        said: counter.said.map(|(words, _)| words),
        // (The prices move slowly.)
        tick: (now / 12.0) as i64,
    };
    if counter.built.as_ref() == Some(&wanted) {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    let place = if system == nav::SOL {
        t("Everlasting Encounter", "Éternelle Rencontre").to_string()
    } else {
        cosmos
            .nav
            .star_beacon(system)
            .and_then(|id| cosmos.nav.beacon(id))
            .map_or(String::new(), |b| b.name(french()).to_string())
    };
    let small = crate::touch::on();
    commands
        .spawn((
            Root,
            InGame,
            Pickable::IGNORE,
            GlobalZIndex(6),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Interaction::default(),
                ui::paper(WARM),
                Node {
                    width: ui::by(580.0, 640.0),
                    max_width: Val::Percent(96.0),
                    max_height: Val::Percent(if small { 97.0 } else { 80.0 }),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(if small { 6.0 } else { 10.0 }),
                    ..ui::panel(UiRect::all(Val::Px(if small { 10.0 } else { 16.0 })))
                },
            ))
            .with_children(|panel| {
                head(panel, &icons, &wanted, place);
                if !wanted.pays {
                    panel.spawn(ui::label(
                        t(
                            "Nothing is paid for in creative: one trades in survival.",
                            "En créatif, rien ne se paie : le commerce est pour la survie.",
                        ),
                        13.0,
                        500,
                        WARM,
                    ));
                }
                if wanted.auctions {
                    offer(panel, &icons, &wanted);
                }
                panel
                    .spawn((
                        List,
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(4.0),
                            min_height: Val::Px(0.0),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        },
                        ScrollPosition(Vec2::new(0.0, counter.scrolled)),
                    ))
                    .with_children(|list| {
                        if wanted.auctions {
                            lots(list, &icons, &wanted, &session.name);
                        } else {
                            goods(list, &wanted, now);
                        }
                    });
                let words = wanted.said.unwrap_or(if wanted.auctions {
                    t(
                        "The auctions are the same at every post.",
                        "Les enchères sont les mêmes à tous les comptoirs.",
                    )
                } else {
                    t(
                        "Each star has its own prices, and they drift: buy here, sell elsewhere.",
                        "Chaque étoile a ses prix, qui varient : achetez ici, vendez ailleurs.",
                    )
                });
                let color = if wanted.said.is_some() { WARM } else { SOFT };
                panel.spawn(ui::label(words, 12.0, 500, color));
            });
        });
    counter.built = Some(wanted);
}

fn head(panel: &mut ChildSpawnerCommands, icons: &Icons, built: &Built, place: String) {
    panel.spawn(row(10.0)).with_children(|line| {
        line.spawn(ui::icon(icons, Icon::Coin, 24.0, WARM));
        line.spawn(ui::label(t("Trading post", "Comptoir"), 18.0, 700, BRIGHT));
        line.spawn(ui::label(place, 13.0, 500, SOFT));
        line.spawn(Node {
            margin: UiRect::left(Val::Auto),
            ..row(6.0)
        })
        .with_children(|purse| {
            photons(purse, icons, built.purse.photons.to_string(), 16.0);
        });
        line.spawn(button(Does::Shut, "×".into(), 42.0, BRIGHT, true));
    });
    panel.spawn(row(6.0)).with_children(|line| {
        for (auctions, words) in [
            (false, t("Market", "Marché")),
            (true, t("Auctions", "Enchères")),
        ] {
            let color = if built.auctions == auctions {
                ACCENT
            } else {
                SOFT
            };
            line.spawn(button(Does::Tab(auctions), words.into(), 86.0, color, true));
        }
        if built.hold > 0 {
            let words = format!("{} ({})", t("Unload", "Décharger"), built.hold);
            line.spawn(button(Does::Unload, words, 60.0, GO, true));
        }
        line.spawn(Node {
            margin: UiRect::left(Val::Auto),
            ..row(4.0)
        })
        .with_children(|amounts| {
            for amount in AMOUNTS {
                let color = if built.amount == amount { ACCENT } else { SOFT };
                let words = amount.name().to_string();
                amounts.spawn(button(Does::Amount(amount), words, 42.0, color, true));
            }
        });
    });
}

/// What is sold and bought there, and for how much.
fn goods(list: &mut ChildSpawnerCommands, built: &Built, now: f64) {
    let purse = &built.purse;
    // What one has comes first.
    let mut all = GOODS;
    all.sort_by_key(|good| purse.has(*good) == 0);
    for good in all {
        let has = purse.has(good);
        let sells = built.amount.of(has);
        let buys = to_buy(built.amount, built.system, good, purse, now);
        let gets = market::sold_for(built.system, good, sells, now);
        let costs = market::bought_for(built.system, good, buys, now);
        let can_sell = built.pays && has >= sells;
        let can_buy = built.pays && costs <= purse.photons && has + buys <= good.most();
        list.spawn((
            tip_of_good(good),
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                border_radius: ui::corners(8.0),
                ..row(8.0)
            },
            BackgroundColor(ui::FAINT),
        ))
        .with_children(|line| {
            line.spawn(dot(good));
            line.spawn(ui::label(good.name(french()), 14.0, 600, BRIGHT));
            line.spawn(ui::label(format!("× {has}"), 13.0, 600, SOFT));
            let price = market::price(built.system, good, now);
            line.spawn((
                ui::label(crate::space::number(price, 1), 13.0, 600, WARM),
                Node {
                    margin: UiRect::left(Val::Auto),
                    ..default()
                },
            ));
            let sell = format!("{} {sells}  +{gets}", t("Sell", "Vendre"));
            line.spawn(button(Does::Sell(good, sells), sell, 134.0, GO, can_sell));
            let buy = format!("{} {buys}  −{costs}", t("Buy", "Acheter"));
            line.spawn(button(Does::Buy(good, buys), buy, 134.0, WARM, can_buy));
        });
    }
}

/// A lot to offer: of what, how many, for how much.
fn offer(panel: &mut ChildSpawnerCommands, icons: &Icons, built: &Built) {
    let good = built.good;
    let has = built.purse.has(good);
    let count = built.amount.of(has);
    let price = ((good.worth() * count as f64 * SHARES[built.share]).round() as u64).max(1);
    let can = built.pays && has >= count && price <= market::DEAREST;
    panel
        .spawn((
            Node {
                padding: UiRect::all(Val::Px(7.0)),
                border_radius: ui::corners(9.0),
                ..row(8.0)
            },
            BackgroundColor(ui::WELL),
        ))
        .with_children(|line| {
            line.spawn(dot(good));
            let words = format!("{} ›", good.name(french()));
            line.spawn(button(Does::NextGood, words, 110.0, BRIGHT, true));
            line.spawn(ui::label(format!("{count} / {has}"), 13.0, 600, SOFT));
            line.spawn(Node {
                margin: UiRect::left(Val::Auto),
                ..row(6.0)
            })
            .with_children(|prices| {
                prices.spawn(button(Does::Cheaper, "−".into(), 38.0, BRIGHT, true));
                photons(prices, icons, price.to_string(), 14.0);
                prices.spawn(button(Does::Dearer, "+".into(), 38.0, BRIGHT, true));
            });
            let words = t("Offer", "Mettre en vente").to_string();
            line.spawn(button(Does::Offer(count, price), words, 80.0, GO, can));
        });
}

/// What everyone offers.
fn lots(list: &mut ChildSpawnerCommands, icons: &Icons, built: &Built, name: &str) {
    if built.lots.is_empty() {
        list.spawn(ui::label(
            t(
                "Nothing is offered now. The first lot may be yours.",
                "Rien n'est en vente pour l'instant. Le premier lot peut être le vôtre.",
            ),
            13.0,
            500,
            SOFT,
        ));
    }
    let mut lots: Vec<&Lot> = built.lots.iter().collect();
    // One's own first, then by kind, the cheapest first.
    let each = |l: &Lot| l.price as f64 / l.count.max(1) as f64;
    lots.sort_by(|a, b| {
        (a.seller != name, a.good)
            .cmp(&(b.seller != name, b.good))
            .then(each(a).total_cmp(&each(b)))
    });
    for lot in lots {
        let mine = lot.seller == name;
        let held = built.purse.has(lot.good);
        let can =
            built.pays && lot.price <= built.purse.photons && held + lot.count <= lot.good.most();
        list.spawn((
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                border_radius: ui::corners(8.0),
                ..row(8.0)
            },
            BackgroundColor(if mine { ui::REST } else { ui::FAINT }),
        ))
        .with_children(|line| {
            line.spawn(dot(lot.good));
            let what = format!("{} × {}", lot.count, lot.good.name(french()));
            line.spawn(ui::label(what, 14.0, 600, BRIGHT));
            let by = if mine {
                t("yours", "à vous").to_string()
            } else {
                format!("{} {}", t("by", "de"), lot.seller)
            };
            line.spawn(ui::label(by, 12.0, 500, SOFT));
            line.spawn(Node {
                margin: UiRect::left(Val::Auto),
                ..row(5.0)
            })
            .with_children(|price| photons(price, icons, lot.price.to_string(), 14.0));
            if mine {
                let words = t("Take back", "Retirer").to_string();
                line.spawn(button(
                    Does::Withdraw(lot.id),
                    words,
                    86.0,
                    SOFT,
                    built.pays,
                ));
            } else {
                let words = t("Buy", "Acheter").to_string();
                line.spawn(button(Does::Take(lot.id), words, 86.0, GO, can));
            }
        });
    }
}

/// The wheel (or a finger) goes through what does not fit; where it was is kept as the panel is
/// made again. The buttons that do something are given their part.
#[allow(clippy::type_complexity)]
fn scroll(
    mut commands: Commands,
    wheel: Res<AccumulatedMouseScroll>,
    mut counter: ResMut<Counter>,
    fresh: Query<(Entity, &Pressable), Added<Pressable>>,
    mut lists: Query<(&mut ScrollPosition, &ComputedNode), With<List>>,
) {
    for (entity, Pressable(does, can)) in &fresh {
        if *can {
            commands.entity(entity).insert((*does, Button));
        }
    }
    if !counter.open || wheel.delta.y == 0.0 {
        return;
    }
    for (mut at, node) in &mut lists {
        let lines = match wheel.unit {
            MouseScrollUnit::Line => wheel.delta.y * 38.0,
            MouseScrollUnit::Pixel => wheel.delta.y,
        };
        let most = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        at.y = (at.y - lines).clamp(0.0, most);
        counter.scrolled = at.y;
    }
}

// ---- The hints ----

#[derive(Component, Clone, Copy, PartialEq)]
enum Hint {
    /// At a counter, on foot.
    Foot,
    /// Near a post, flying.
    Flight,
    /// The seed in hand, on the ground of a world.
    Seed,
}

fn spawn_hints(mut commands: Commands) {
    for (hint, key, cap, words) in [
        (Hint::Foot, KeyCode::KeyE, "E", t("Trade", "Commercer")),
        (
            Hint::Flight,
            KeyCode::KeyT,
            "T",
            t("Trade with the post", "Commercer avec le comptoir"),
        ),
        (
            Hint::Seed,
            KeyCode::KeyE,
            "E",
            t("Sow the seed here", "Planter la graine ici"),
        ),
    ] {
        commands.spawn((
            InGame,
            hint,
            ui::Asks(key),
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Percent(if hint == Hint::Flight { 66.0 } else { 58.0 }),
                justify_content: JustifyContent::Center,
                ..default()
            },
            children![(
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    ..ui::panel(UiRect::axes(Val::Px(12.0), Val::Px(6.0)))
                },
                ui::paper(WARM),
                children![ui::small_key(cap), ui::label(words, 14.0, 600, BRIGHT)],
            )],
        ));
    }
}

fn show_hints(
    counter: Res<Counter>,
    seed: Res<Seed>,
    mouse: Res<crate::player::Mouse>,
    mut hints: Query<(&Hint, &mut Visibility)>,
) {
    let free = !counter.open && !mouse.open;
    for (hint, mut seen) in &mut hints {
        let wanted = match hint {
            Hint::Foot => counter.at.is_some() && !counter.flying,
            Hint::Flight => counter.at.is_some() && counter.flying,
            Hint::Seed => seed.0,
        };
        seen.set_if_neq(ui::shown(free && wanted));
    }
}

// ---- The seed ----

/// Whether the seed can be sown where one stands.
#[derive(Resource, Default)]
struct Seed(bool);

/// On the ground of any world, away from any ship, the seed given by those who sow is set in it.
#[allow(clippy::too_many_arguments)]
fn sow(
    keys: Res<ButtonInput<KeyCode>>,
    (session, connection): (Res<Session>, Option<Res<Connection>>),
    journal: Option<Res<crate::journal::Journal>>,
    (ghost, helm): (Res<Ghost>, Res<Helm>),
    compas: Option<Res<crate::compas::Compas>>,
    underfoot: Res<crate::player::Underfoot>,
    mut seed: ResMut<Seed>,
    walkers: Query<(&Player, &Footing, &Transform)>,
    ships: Query<(&Ship, &Transform)>,
) {
    let given = journal.is_some_and(|j| j.done(quests::CONTACT) && !j.done(quests::SEED));
    let free = !ghost.on && helm.ship.is_none() && !compas.is_some_and(|c| c.active);
    let spot = (|| {
        if !given || !free {
            return None;
        }
        let (player, footing, at) = walkers.single().ok()?;
        let site: &Site = underfoot.0.as_ref()?;
        if site.frame != footing.frame || !player.grounded {
            return None;
        }
        let about = ships
            .iter()
            .filter(|(s, _)| s.frame == footing.frame)
            .map(|(s, t)| (s, t.translation));
        if crate::ship::in_reach(about, at.translation, &session.name).is_some() {
            return None;
        }
        let ahead = at.translation + Quat::from_rotation_y(player.heading) * Vec3::NEG_Z * 3.0;
        Some(site.frame_under(ahead.x, ahead.z))
    })();
    if seed.0 != spot.is_some() {
        seed.0 = spot.is_some();
    }
    if let (Some(frame), Some(connection)) = (spot, connection)
        && keys.just_pressed(KeyCode::KeyE)
    {
        connection.send(ClientMessage::Sow { frame });
    }
}

// ---- What the posts look like ----

/// The posts and the rocks of the system one is in.
#[derive(Resource, Default)]
struct Stalls {
    of: Option<usize>,
    roots: Vec<Entity>,
    making: Vec<(Task<Grid>, Entity)>,
}

/// A coin of light turning over a counter; hung by whoever has the counter.
#[derive(Component)]
pub struct Sign;

/// It turns on itself, radians a second.
#[derive(Component)]
struct Turning(f32);

/// How high a sign is over its counter, metres.
pub const SIGN_HIGH: f32 = 2.75;

/// Where the rocks one can mine by the posts of the great systems are.
pub fn rocks() -> &'static [(Frame, Vec3, f32)] {
    static ROCKS: std::sync::LazyLock<Vec<(Frame, Vec3, f32)>> = std::sync::LazyLock::new(|| {
        let nav = Nav::new();
        (0..nav.systems.len())
            .filter_map(|s| market::rock(&nav, s))
            .map(|(frame, at, radius)| (frame, Vec3::from_array(at), radius))
            .collect()
    });
    &ROCKS
}

/// What a ship does not fly through there, in the frame it is in.
pub fn solid(nav: &Nav, frame: Frame) -> Vec<(Vec3, f32)> {
    let post = market::post(nav, nav.system_of(frame))
        // (The Sun's is met by its voxels, as the station is.)
        .filter(|(there, _)| *there == frame && frame != Frame::Station)
        .map(|(_, at)| (Vec3::from_array(at), market::POST_SIZE * 0.9));
    let rock = rocks()
        .iter()
        .find(|(there, ..)| *there == frame)
        .map(|(_, at, radius)| (*at, *radius));
    post.into_iter().chain(rock).collect()
}

fn settle(
    mut commands: Commands,
    cosmos: Res<Cosmos>,
    frames: Res<Frames>,
    stations: Query<Entity, With<Station>>,
    mut stalls: ResMut<Stalls>,
    mut queue: ResMut<MeshQueue>,
) {
    let system = cosmos.shown;
    if frames.drawn != Some(system) {
        return;
    }
    let Ok(station) = stations.single() else {
        return;
    };
    // (Taken down with their frames when the system shown changes.)
    let lost = stalls
        .roots
        .iter()
        .any(|r| commands.get_entity(*r).is_err());
    if stalls.of != Some(system) || lost {
        for root in std::mem::take(&mut stalls.roots) {
            if let Ok(mut root) = commands.get_entity(root) {
                root.despawn();
            }
        }
        stalls.making.clear();
        stalls.of = Some(system);
        let entity_of = |frame: Frame| match frame {
            Frame::Station => Some(station),
            Frame::Beacon(id) => frames.beacons.get(&id).copied(),
            _ => None,
        };
        let pool = AsyncComputeTaskPool::get();
        if let Some((frame, at)) = market::post(&cosmos.nav, system)
            && let Some(parent) = entity_of(frame)
        {
            let root = commands
                .spawn((
                    InGame,
                    Transform::from_translation(Vec3::from_array(at)),
                    Visibility::default(),
                    ChildOf(parent),
                ))
                .id();
            let coin = commands
                .spawn((
                    Turning(0.35),
                    Transform::from_xyz(0.0, 168.0, 0.0),
                    Visibility::default(),
                    ChildOf(root),
                ))
                .id();
            let body = commands
                .spawn((Transform::default(), Visibility::default(), ChildOf(root)))
                .id();
            stalls.roots.push(root);
            // (The Sun's has the station's light.)
            let flooded = frame != Frame::Station;
            stalls
                .making
                .push((pool.spawn(async move { post_grid(flooded) }), body));
            stalls
                .making
                .push((pool.spawn(async { coin_grid(4.0, 42.0) }), coin));
        }
        if let Some((frame, at, radius)) = market::rock(&cosmos.nav, system)
            && let Some(parent) = entity_of(frame)
        {
            let root = commands
                .spawn((
                    InGame,
                    Turning(0.006),
                    Transform::from_translation(Vec3::from_array(at)),
                    Visibility::default(),
                    ChildOf(parent),
                ))
                .id();
            stalls.roots.push(root);
            let seed = system as u32;
            stalls
                .making
                .push((pool.spawn(async move { rock_grid(radius, seed) }), root));
        }
        // The signs over the counters.
        let counters: Vec<(Entity, [f32; 3])> = if system == nav::SOL {
            market::COUNTERS.map(|at| (station, at)).to_vec()
        } else if cosmos.nav.system_of(Frame::platform()) == system {
            entity_of(Frame::platform())
                .map(|e| (e, market::PLATFORM_COUNTER))
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        for (parent, at) in counters {
            let sign = commands.spawn((InGame, sign(at), ChildOf(parent))).id();
            stalls.roots.push(sign);
        }
    }
    stalls.making.retain_mut(|(task, holder)| {
        let Some(grid) = block_on(future::poll_once(task)) else {
            return true;
        };
        if commands.get_entity(*holder).is_err() {
            return false;
        }
        for (finish, mesh) in grid.meshes() {
            queue.show(*holder, finish, mesh);
        }
        if let Some((min, max)) = grid.bounds() {
            commands.entity(*holder).insert(Solid { grid, min, max });
        }
        false
    });
}

/// A sign over a counter, in the counter's frame.
pub fn sign(counter: [f32; 3]) -> impl Bundle {
    (
        Sign,
        Turning(0.9),
        Transform::from_translation(Vec3::from_array(counter) + Vec3::Y * SIGN_HIGH),
        Visibility::default(),
    )
}

fn dress(signs: Query<Entity, Added<Sign>>, mut queue: ResMut<MeshQueue>) {
    for sign in &signs {
        for (finish, mesh) in coin_grid(0.05, 0.42).meshes() {
            queue.show(sign, finish, mesh);
        }
    }
}

fn spin(time: Res<Time>, mut turning: Query<(&Turning, &mut Transform)>) {
    let dt = time.delta_secs();
    for (Turning(rate), mut at) in &mut turning {
        at.rotate_y(rate * dt);
    }
}

fn grid(scale: f32) -> (Grid, Paints) {
    let mut grid = Grid::with_origin(scale, Vec3::splat(-scale / 2.0)).with_region(4);
    let p = Paints::new(&mut grid);
    (grid, p)
}

/// A photon's coin: a ring of gold light, and a sun's rays in it.
fn coin_grid(scale: f32, radius: f32) -> Grid {
    let (mut g, p) = grid(scale);
    let half = Vec3::new(radius, radius, scale * 1.2);
    g.shape(-half, half, |c| {
        let r = c.xy().length() / radius;
        let ray = (c.y.atan2(c.x) * 4.0).cos();
        if r > 1.0 {
            None
        } else if r > 0.8 {
            Some(p.neon_amber)
        } else if r < 0.27 || (r < 0.64 && r > 0.36 && ray > 0.55) {
            Some(p.light)
        } else {
            None
        }
    });
    g
}

/// A trading post: a tower through a wheel, its warehouses hung between the spokes. `flooded`: its
/// hull has lights of its own on it, for where it stands against its star, or far from any light.
fn post_grid(flooded: bool) -> Grid {
    let (mut g, p) = grid(5.0);
    let gold = g.paint([0.62, 0.36, 0.1], Finish::Metal);
    // Each paint of the hull, and what it is under the lights: well lit, less, hardly. Strong ones:
    // near a star the visor is down.
    let floods: Vec<(Voxel, [Voxel; 3])> = [
        (p.panel, [0.3, 0.32, 0.42]),
        (p.pale, [0.34, 0.35, 0.42]),
        (p.midnight, [0.07, 0.08, 0.17]),
        (gold, [0.46, 0.25, 0.06]),
        (p.steel, [0.16, 0.18, 0.24]),
        (p.dark_steel, [0.08, 0.09, 0.13]),
        (p.teal, [0.05, 0.3, 0.3]),
        (p.plum, [0.26, 0.08, 0.28]),
        (p.deep_blue, [0.07, 0.12, 0.38]),
    ]
    .into_iter()
    .filter(|_| flooded)
    .map(|(paint, color)| {
        let under = [2.8, 1.6, 0.8].map(|k| g.paint(color.map(|c| c * k), Finish::Glow));
        (paint, under)
    })
    .collect();
    // The lights are over the wheel, turned to it, and at the tower's two ends.
    let shade = |c: Vec3| {
        let flat = c.xz().length();
        let lit = if flat < 50.0 {
            (c.y.abs() - 24.0) / 90.0
        } else {
            0.5 - c.y / 40.0
        };
        (lit * 3.0).clamp(0.0, 2.0) as usize
    };
    let reach = Vec3::new(185.0, 135.0, 185.0);
    let dice = |c: Vec3, size: f32, seed: u32| {
        (hash((c / size).floor().as_ivec3(), seed) % 1_000) as f32 / 1_000.0
    };
    let hull = |c: Vec3| {
        let flat = c.xz().length();
        let way = c.z.atan2(c.x);
        // The tower, wider at its middle, its ends drawn in.
        let high = c.y.abs();
        let wide = if high > 105.0 {
            26.0 - (high - 105.0) * 0.6
        } else if high < 26.0 {
            44.0
        } else {
            26.0
        };
        if flat < wide {
            if flat < wide - 11.0 {
                return None;
            }
            let band = c.y.rem_euclid(20.0) < 5.0;
            return Some(if high < 5.0 {
                p.neon_amber
            } else if band && dice(c, 10.0, 3) < 0.6 {
                p.window
            } else if high > 105.0 {
                gold
            } else if band {
                p.midnight
            } else {
                p.panel
            });
        }
        // The wheel.
        let off = Vec2::new(flat - 158.0, c.y);
        let tube = off.length();
        if tube < 24.0 {
            if tube < 13.0 {
                return None;
            }
            let ribs = (way * 24.0).cos() > 0.8;
            return Some(if off.x > 18.0 && off.y.abs() < 5.0 {
                p.neon_cyan
            } else if off.y > 9.0 && off.y < 16.0 && dice(c, 10.0, 7) < 0.45 {
                p.window
            } else if ribs {
                gold
            } else {
                p.pale
            });
        }
        // Its spokes, and what is stored between them.
        let sixth = std::f32::consts::TAU / 6.0;
        let turn = (way + sixth / 2.0).rem_euclid(sixth) - sixth / 2.0;
        let aside = turn.sin() * flat;
        if flat < 140.0 && aside.abs() < 7.0 && high < 7.0 {
            return Some(p.steel);
        }
        let turn = way.rem_euclid(sixth) - sixth / 2.0;
        let aside = turn.sin() * flat;
        if (62.0..128.0).contains(&flat) && aside.abs() < 24.0 && high < 38.0 {
            let crate_ = Vec3::new(aside + 100.0, c.y + 100.0, flat);
            let inner = crate_.rem_euclid(Vec3::new(24.0, 20.0, 33.0));
            if inner.x < 5.0 || inner.y < 5.0 {
                return (inner.x < 5.0 && inner.y < 5.0).then_some(p.dark_steel);
            }
            let which = (crate_ / Vec3::new(24.0, 20.0, 33.0)).floor() * 7.0
                + Vec3::splat((way / sixth).floor() * 40.0);
            let pick = hash(which.as_ivec3(), 5) % 6;
            return match pick {
                0 => None,
                1 => Some(p.teal),
                2 => Some(p.plum),
                3 => Some(gold),
                4 => Some(p.deep_blue),
                _ => Some(p.steel),
            };
        }
        None
    };
    g.shape(-reach, reach, |c| {
        let paint = hull(c)?;
        let under = floods.iter().find(|(p, _)| *p == paint);
        Some(under.map_or(paint, |(_, lit)| lit[shade(c)]))
    });
    g
}

/// A rock bearing ore: a ball pushed in and out, its veins alight.
fn rock_grid(radius: f32, seed: u32) -> Grid {
    let (mut g, p) = grid(10.0);
    let dull = g.paint([0.16, 0.13, 0.11], Finish::Matte);
    let dark = g.paint([0.08, 0.07, 0.065], Finish::Matte);
    let shift = seed as f32 * 0.7;
    let waves = |c: Vec3, size: f32| {
        let q = c / size + Vec3::splat(shift);
        ((q.x).sin() * (q.y * 1.3).cos()
            + (q.z * 1.1 + q.x * 0.7).sin() * 0.7
            + (q.y * 1.7 - q.z * 0.9).cos() * 0.5)
            / 2.2
    };
    g.shape(Vec3::splat(-radius), Vec3::splat(radius), |c| {
        let ground = radius * (0.84 + 0.1 * waves(c, 70.0) + 0.05 * waves(c, 26.0));
        let deep = ground - c.length();
        if !(0.0..34.0).contains(&deep) {
            return None;
        }
        let vein = waves(c, 34.0).abs() < 0.035 && waves(c, 90.0) > 0.0;
        Some(if vein {
            p.neon_magenta
        } else if waves(c, 48.0) > 0.25 {
            dark
        } else {
            dull
        })
    });
    g
}

/// Whether a rock within reach is one of the posts'.
pub fn rock_of(frame: Frame) -> Option<(Vec3, f32)> {
    rocks()
        .iter()
        .find(|(there, ..)| *there == frame)
        .map(|(_, at, radius)| (*at, *radius))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_post_is_within_its_size_and_not_too_heavy() {
        for flooded in [false, true] {
            let grid = post_grid(flooded);
            let far = |p: IVec3| grid.center(p).abs().max_element() + grid.scale / 2.0;
            let most = grid.voxels().map(|(p, _)| far(p)).fold(0.0, f32::max);
            assert!(most > 150.0 && most <= market::POST_SIZE, "{most}");
            let faces: usize = grid.meshes().iter().map(|(_, m)| m.count_vertices()).sum();
            assert!(faces < 160_000, "{faces}");
        }
    }

    #[test]
    fn one_buys_no_more_than_one_can() {
        let purse = Purse {
            photons: 100,
            ore: 0,
            goods: vec![(Good::Gold, 199)],
        };
        for good in GOODS {
            let count = to_buy(Amount::All, 0, good, &purse, 5.0);
            if good != Good::Gold {
                // (One is asked for even of what is too dear: the post says no.)
                let paid = market::bought_for(0, good, count, 5.0);
                assert!(paid <= 100 || count == 1, "{good:?}");
                assert!(count == good.most() || market::bought_for(0, good, count + 1, 5.0) > 100);
            } else {
                assert_eq!(count, 1);
            }
        }
        assert_eq!(Amount::All.of(37), 37);
    }

    #[test]
    fn the_great_systems_have_a_rock_to_mine() {
        // (The Sun's is the great asteroid.)
        assert_eq!(rocks().len(), 2);
        for (frame, at, radius) in rocks() {
            assert_eq!(rock_of(*frame), Some((*at, *radius)));
            assert_eq!(solid(&Nav::new(), *frame).len(), 2);
        }
    }
}
