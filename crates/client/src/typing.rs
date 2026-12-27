//! Fields one types in: the searches of the navigation and of the Compas's materials. A click on
//! one gives it the keyboard; while it has it, what is typed goes there and the game's keys do
//! nothing (one does not walk off while writing a name). Enter, Escape or a click elsewhere gives
//! the keyboard back.
//!
//! They are the engine's own fields: a caret one moves, a selection by the mouse, by Shift and the
//! arrows or by Ctrl+A, copied and pasted.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::{FocusCause, InputFocus, InputFocusSystems};
use bevy::prelude::*;
use bevy::text::{EditableText, TextCursorStyle, TextEdit};

use crate::ui::{self, ACCENT, BRIGHT, SOFT};

pub struct TypingPlugin;

impl Plugin for TypingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Typing>()
            .add_systems(PreUpdate, type_in.after(InputFocusSystems::Dispatch))
            .add_systems(Update, (focus, show).chain());
    }
}

/// The field that has the keyboard, if one has.
#[derive(Resource, Default)]
pub struct Typing(pub Option<Entity>);

/// What is written in a field, and what it says while empty.
#[derive(Component, Default)]
pub struct Field {
    pub text: String,
    pub hint: String,
    /// What was last written in it, as the engine's field has it.
    known: String,
}

#[derive(Component)]
struct Hint;

/// How long a field's text may be.
pub const LONGEST: usize = 40;

/// How the caret and what is selected show: the same bright letters on a strong violet ground. (The
/// engine leaves the last letter its own colour: it must read on that ground.)
pub fn selection() -> TextCursorStyle {
    TextCursorStyle {
        color: ui::WARM,
        selection_color: Color::srgb(0.34, 0.31, 0.78),
        unfocused_selection_color: Color::srgba(0.34, 0.31, 0.78, 0.6),
        selected_text_color: None,
    }
}

/// A field, so wide, saying `hint` while nothing is written in it.
pub fn field(hint: impl Into<String>, width: Val) -> impl Bundle {
    let hint = hint.into();
    (
        Field {
            hint: hint.clone(),
            ..default()
        },
        Interaction::default(),
        EditableText {
            max_characters: Some(LONGEST),
            allow_newlines: false,
            visible_lines: Some(1.0),
            ..EditableText::new("")
        },
        TextLayout::no_wrap(),
        TextFont::from_font_size(13.0).with_font_weight(FontWeight(500)),
        TextColor(BRIGHT),
        selection(),
        Node {
            width,
            height: Val::Px(30.0),
            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(8.0)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(ui::WELL),
        BorderColor::all(SOFT.with_alpha(0.35)),
        children![(
            Hint,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(10.0),
                top: Val::Px(6.0),
                ..default()
            },
            ui::label(hint, 13.0, 500, SOFT.with_alpha(0.7))
        )],
    )
}

/// What is typed goes to the field that has the keyboard (the engine sees to it), and nothing of
/// the game hears it.
fn type_in(
    mut typing: ResMut<Typing>,
    mut focus: ResMut<InputFocus>,
    mut typed: MessageReader<KeyboardInput>,
    fields: Query<(), With<Field>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    typing.0 = focus.get().filter(|e| fields.contains(*e));
    if typing.0.is_none() {
        typed.clear();
        return;
    }
    let done = typed.read().any(|input| {
        let ends = matches!(input.logical_key, Key::Enter | Key::Escape | Key::Tab);
        input.state.is_pressed() && ends
    });
    if done {
        focus.clear();
    }
    // (What is held, Ctrl or Shift, is still known by its name: the engine's field asks.)
    keys.reset_all();
}

/// A click on a field gives it the keyboard; a click elsewhere, or the field hidden, takes it back.
fn focus(
    buttons: Res<ButtonInput<MouseButton>>,
    mut focus: ResMut<InputFocus>,
    fields: Query<(Entity, &Interaction, &InheritedVisibility), With<Field>>,
) {
    let has = focus.get().filter(|e| fields.contains(*e));
    // (On a phone its own keyboard comes up: `touch.rs`.)
    let phone = crate::touch::on() && crate::phone::WRITES;
    if buttons.just_pressed(MouseButton::Left) && !phone {
        let clicked = (fields.iter())
            .find(|(_, i, seen)| **i == Interaction::Pressed && seen.get())
            .map(|(e, _, _)| e);
        match clicked {
            Some(field) if has != Some(field) => focus.set(field, FocusCause::Pressed),
            None if has.is_some() => focus.clear(),
            _ => {}
        }
        return;
    }
    if let Some(entity) = has
        && (phone || fields.get(entity).is_ok_and(|(_, _, seen)| !seen.get()))
    {
        focus.clear();
    }
}

/// What is written in the fields, for the game; what the game writes in them; their hints.
fn show(
    focus: Res<InputFocus>,
    mut fields: Query<(
        Entity,
        &mut Field,
        &mut EditableText,
        &Children,
        &mut BorderColor,
    )>,
    mut hints: Query<(&mut Text, &mut Visibility), With<Hint>>,
) {
    for (entity, mut field, mut written, children, mut border) in &mut fields {
        let typed = focus.get() == Some(entity);
        border.set_if_neq(BorderColor::all(if typed {
            ACCENT
        } else {
            SOFT.with_alpha(0.35)
        }));
        if field.text != field.known {
            // Written by the game, or by a phone's keyboard.
            written.queue_edit(TextEdit::SelectAll);
            written.queue_edit(if field.text.is_empty() {
                TextEdit::Delete
            } else {
                TextEdit::Insert(field.text.as_str().into())
            });
            field.known = field.text.clone();
        } else {
            let now = written.value().to_string();
            if now != field.known {
                field.text.clone_from(&now);
                field.known = now;
            }
        }
        for child in children.iter() {
            if let Ok((mut text, mut seen)) = hints.get_mut(child) {
                ui::set_text(&mut text, &field.hint);
                seen.set_if_neq(ui::shown(field.text.is_empty() && !typed));
            }
        }
    }
}

/// Whether a name answers a search: every word of it is in the name, whatever the case and the
/// accents.
pub fn matches(name: &str, search: &str) -> bool {
    let name = plain(name);
    plain(search)
        .split_whitespace()
        .all(|word| name.contains(word))
}

/// Lower case, without accents.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'û' | 'ü' | 'ù' | 'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_finds_names_whatever_the_case_and_the_accents() {
        assert!(matches("Éternelle Rencontre", "eter"));
        assert!(matches("Néon cyan", "NEON cy"));
        assert!(matches("Tau Ceti e", "ceti tau"));
        assert!(!matches("Proxima b", "tau"));
        assert!(matches("Proxima b", ""));
    }
}
