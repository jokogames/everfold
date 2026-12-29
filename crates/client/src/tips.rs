//! What is not obvious says what it is: the mouse left a moment over it, or a finger held on it,
//! opens a small card with its name, a sentence or two, and its key when it has one.
//!
//! To give one to anything of the interface, put a [`Tip`] on its entity: nothing else is needed.
//! (`Tip::new(t("Name", "Nom"), t("What it does.", "Ce que ça fait.")).key("P")`.) One with no
//! title is not shown.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::ui::{self, ACCENT, BRIGHT, SOFT};

pub struct TipsPlugin;

impl Plugin for TipsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Told>()
            .add_systems(Startup, spawn)
            .add_systems(Update, point);
    }
}

/// What is said of it, to who points at it.
#[derive(Component, Clone, PartialEq, Default, Debug)]
#[require(Interaction)]
pub struct Tip {
    title: String,
    text: String,
    key: &'static str,
}

impl Tip {
    pub fn new(title: impl Into<String>, text: impl Into<String>) -> Self {
        Tip {
            title: title.into(),
            text: text.into(),
            key: "",
        }
    }

    /// The key that does the same.
    pub fn key(self, key: &'static str) -> Self {
        Tip { key, ..self }
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn title(&self) -> &str {
        &self.title
    }
}

/// How long a mouse stays over it before it opens, and a finger; and how long it stays once the
/// finger is gone, seconds.
const REST: f64 = 0.4;
pub const HOLD: f32 = 0.45;
const STAYS: f64 = 2.8;

/// The card, and its widest.
#[derive(Component)]
struct Card;
const WIDE: f32 = 300.0;
/// So many letters at most on a line, to be sure they fit.
const ONE_LINE: usize = 38;

/// What is being pointed at.
#[derive(Resource, Default)]
struct Told {
    tip: Option<Tip>,
    since: f64,
    until: f64,
    seen: bool,
    /// Pressed: nothing more is said of it until something else is pointed at.
    quiet: bool,
    /// Its middle and its size, in the interface's pixels.
    at: (Vec2, Vec2),
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Card,
        Visibility::Hidden,
        Pickable::IGNORE,
        GlobalZIndex(90),
        Node {
            position_type: PositionType::Absolute,

            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(3.0),
            ..ui::panel(UiRect::axes(Val::Px(12.0), Val::Px(8.0)))
        },
        ui::paper(ACCENT),
    ));
}

/// Where a card of this size goes, for something with this middle and size, on such a screen:
/// under it (over it for a finger, which hides what is below), else on its other side.
fn beside(middle: Vec2, size: Vec2, card: Vec2, screen: Vec2, over: bool) -> Vec2 {
    let gap = 8.0;
    let x = (middle.x - card.x / 2.0).clamp(gap, (screen.x - card.x - gap).max(gap));
    let above = middle.y - size.y / 2.0 - gap - card.y;
    let below = middle.y + size.y / 2.0 + gap;
    let fits = |y: f32| y >= gap && y + card.y <= screen.y - gap;
    let (first, second) = if over { (above, below) } else { (below, above) };
    let y = if fits(first) || !fits(second) {
        first
    } else {
        second
    };
    Vec2::new(x, y.clamp(gap, (screen.y - card.y - gap).max(gap)))
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn point(
    mut commands: Commands,
    time: Res<Time>,
    mouse: Option<Res<crate::player::Mouse>>,
    thumbs: Option<Res<crate::touch::Thumbs>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    tips: Query<(
        &Tip,
        &Interaction,
        &InheritedVisibility,
        &ComputedNode,
        &UiGlobalTransform,
    )>,
    mut told: ResMut<Told>,
    mut cards: Query<(Entity, &mut Node, &mut Visibility, &ComputedNode), With<Card>>,
) {
    let (Ok((card, mut node, mut seen, size)), Ok(window)) = (cards.single_mut(), windows.single())
    else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let fingers = crate::touch::on();
    // (While the mouse turns the view it points at nothing; a finger that slides scrolls.)
    let busy =
        !fingers && mouse.is_some_and(|m| m.held) || fingers && thumbs.is_some_and(|t| t.drags());
    let told = &mut *told;
    let pointed = (tips.iter())
        .filter(|(tip, touched, there, ..)| {
            !busy && **touched != Interaction::None && there.get() && !tip.title.is_empty()
        })
        // (The smallest: what is on something else is what one points at.)
        .min_by(|a, b| {
            let area = |n: &ComputedNode| n.size().x * n.size().y;
            area(a.3).total_cmp(&area(b.3))
        });
    if let Some((tip, touched, _, on, place)) = pointed {
        let other = told.tip.as_ref() != Some(tip);
        if other {
            // (A width of its own as soon as it takes several lines: with only a widest one, it
            // is laid out as high as a single line.)
            node.width = if tip.text.chars().count() > ONE_LINE {
                Val::Px(WIDE)
            } else {
                Val::Auto
            };
            commands.entity(card).despawn_related::<Children>();
            commands.entity(card).with_children(|card| {
                card.spawn(Node {
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: Val::Px(12.0),
                    ..default()
                })
                .with_children(|head| {
                    head.spawn(ui::label(tip.title.clone(), 13.5, 700, BRIGHT));
                    if !tip.key.is_empty() {
                        head.spawn(ui::small_key(tip.key));
                    }
                });
                if !tip.text.is_empty() {
                    card.spawn(ui::label(tip.text.clone(), 12.5, 400, SOFT));
                }
            });
            // From one to the next, at once (a moment, for it to be laid out).
            let wait = if fingers { f64::from(HOLD) } else { REST };
            told.since = if told.seen && !fingers {
                now - wait + 0.05
            } else {
                now
            };
            told.tip = Some(tip.clone());
            told.quiet = false;
            told.seen = false;
        }
        if *touched == Interaction::Pressed {
            told.quiet = true;
        }
        let k = on.inverse_scale_factor();
        told.at = (place.translation * k, on.size() * k);
        let wait = if fingers { f64::from(HOLD) } else { REST };
        told.seen = !told.quiet && now - told.since >= wait;
        told.until = now + STAYS;
    } else if told.tip.is_some() && (!fingers || busy || !told.seen || now > told.until) {
        told.tip = None;
        told.seen = false;
    }
    if told.seen {
        let k = size.inverse_scale_factor();
        let screen = window.physical_size().as_vec2() * k;
        let at = beside(told.at.0, told.at.1, size.size() * k, screen, fingers);
        let (left, top) = (Val::Px(at.x), Val::Px(at.y));
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
    }
    seen.set_if_neq(ui::shown(told.seen));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_stays_on_the_screen_and_beside_what_it_is_of() {
        let screen = Vec2::new(844.0, 390.0);
        let card = Vec2::new(280.0, 90.0);
        let size = Vec2::new(50.0, 40.0);
        for x in [0.0, 30.0, 422.0, 840.0] {
            for y in [10.0, 60.0, 195.0, 330.0, 380.0] {
                for over in [false, true] {
                    let middle = Vec2::new(x, y);
                    let at = beside(middle, size, card, screen, over);
                    assert!(at.cmpge(Vec2::ZERO).all() && (at + card).cmple(screen).all());
                    // It hides nothing of it.
                    let (top, low) = (y - size.y / 2.0, y + size.y / 2.0);
                    assert!(at.y >= low || at.y + card.y <= top, "{middle} {over} {at}");
                }
            }
        }
        let middle = Vec2::new(400.0, 200.0);
        assert!(beside(middle, size, card, screen, false).y > middle.y);
        assert!(beside(middle, size, card, screen, true).y < middle.y);
    }
}
