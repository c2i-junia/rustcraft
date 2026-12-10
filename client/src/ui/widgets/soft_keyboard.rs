//! The soft keyboard of a phone, for the text fields.
//!
//! Bevy opens it when a text field takes the focus (`Window::ime_enabled`, which winit turns into
//! a request to show it), but on Android the text typed on it reaches the game neither as keys
//! nor as IME events: GameActivity keeps it in the state of its text input (GameTextInput), which
//! winit leaves unread. `mirror_soft_keyboard` mirrors that state and the focused field into one
//! another, each frame: what the player types goes into the field, what the game writes into the
//! field (a sent message clears it) goes back to the keyboard, and the keyboard's Enter submits.
//!
//! In landscape the keyboard covers the lower half of the screen, where the chat's field is: on a
//! device played by touch the text being typed shows at the top of the screen too
//! (`show_typed_text`).

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::EditableText;

use crate::platform::TOUCH_FIRST;
use crate::ui::theme;

/// Over everything but the dialogs' own overlays: the text typed shows above the screen typed in.
const TYPED_TEXT_Z: i32 = 60;

/// The widest the bar of the typed text grows, in logical px.
const TYPED_TEXT_MAX_WIDTH: f32 = 640.0;

pub(super) fn plugin(app: &mut App) {
    if TOUCH_FIRST {
        app.add_systems(Update, show_typed_text);
    }
    #[cfg(target_os = "android")]
    app.add_systems(
        PreUpdate,
        android::mirror_soft_keyboard.after(bevy::input_focus::InputFocusSystems::Dispatch),
    );
}

/// The bar at the top of the screen that shows the text of the focused field.
#[derive(Component)]
struct TypedText {
    field: Entity,
}

/// The text of the bar.
#[derive(Component)]
struct TypedTextLabel;

/// Shows the text of the focused text field in a bar at the top of the screen while it has the
/// focus, so that it stays in sight above the soft keyboard.
fn show_typed_text(
    mut commands: Commands,
    focus: Res<InputFocus>,
    fields: Query<&EditableText>,
    bars: Query<(Entity, &TypedText)>,
    mut labels: Query<&mut Text, With<TypedTextLabel>>,
    asset_server: Option<Res<AssetServer>>,
) {
    let field = focus.get().filter(|entity| fields.contains(*entity));
    for (bar, shown) in &bars {
        if Some(shown.field) != field {
            commands.entity(bar).despawn();
        }
    }
    let Some(field) = field else {
        return;
    };
    let value = fields
        .get(field)
        .map(|text| text.value().to_string())
        .unwrap_or_default();
    // the caret, as the field shows it at the end of its text
    let shown = format!("{value}_");
    if bars.iter().any(|(_, bar)| bar.field == field) {
        for mut label in &mut labels {
            if label.0 != shown {
                label.0.clone_from(&shown);
            }
        }
        return;
    }
    let Some(asset_server) = asset_server else {
        return;
    };
    let font = crate::ui::assets::load_font(&asset_server);
    commands.spawn((
        TypedText { field },
        Node {
            position_type: PositionType::Absolute,
            top: px(theme::space_s()),
            left: px(0.0),
            right: px(0.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        GlobalZIndex(TYPED_TEXT_Z),
        Pickable::IGNORE,
        children![(
            Node {
                max_width: px(TYPED_TEXT_MAX_WIDTH),
                min_width: percent(40.0),
                padding: UiRect::axes(px(theme::space_m()), px(theme::space_s())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::slot()),
            super::sunken_bevel(),
            Pickable::IGNORE,
            children![(
                TypedTextLabel,
                Text::new(shown),
                TextFont {
                    font: font.into(),
                    font_size: px(theme::font_m()).into(),
                    ..default()
                },
                TextColor(theme::text()),
                TextLayout::linebreak(LineBreak::WordOrCharacter),
                Pickable::IGNORE,
            )],
        )],
    ));
}

/// Characters that take no room and that no key types (zero-width spaces and joiners, the word
/// joiner, the byte-order mark, the soft hyphen), which a keyboard's text may carry along.
#[cfg(any(test, target_os = "android"))]
const INVISIBLE: [char; 6] = [
    '\u{200B}', '\u{200C}', '\u{200D}', '\u{2060}', '\u{FEFF}', '\u{00AD}',
];

/// The text of the soft keyboard as a field takes it, and whether it holds a new line, which is
/// the keyboard's Enter. GameTextInput writes into its text the character of every key event it
/// is sent: `\n` for Enter, `\t` for Tab, `\0` for a key that has none (End, Ctrl, Escape...).
/// Control characters and invisible ones are left out: no field shows them, and some refuse
/// them (a world's name), with nothing to see of why.
#[cfg(any(test, target_os = "android"))]
fn from_keyboard(text: &str) -> (String, bool) {
    let submitted = text.contains(['\n', '\r']);
    let value = text
        .chars()
        .filter(|c| !c.is_control() && !INVISIBLE.contains(c))
        .collect();
    (value, submitted)
}

#[cfg(target_os = "android")]
mod android {
    use bevy::android::android_activity::input::{TextInputState, TextSpan};
    use bevy::ecs::message::MessageCursor;
    use bevy::ecs::system::NonSendMarker;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::ButtonState;
    use bevy::input_focus::InputFocus;
    use bevy::prelude::*;
    use bevy::text::EditableText;
    use bevy::window::PrimaryWindow;

    use crate::ui::widgets::text_field::set_text;

    /// A real Enter within this many frames of the keyboard's new line already submitted it.
    const ENTER_FRAMES: u32 = 3;

    /// What the mirror last saw.
    #[derive(Default)]
    pub(super) struct Mirror {
        /// The text field it mirrors, the focused one.
        field: Option<Entity>,
        /// The text the keyboard holds, as last read or written.
        keyboard: String,
        /// The frames since an Enter key came, a hardware keyboard's.
        since_enter: u32,
        keys: MessageCursor<KeyboardInput>,
    }

    /// The keyboard's state for `text`, the caret at its end.
    fn state_of(text: &str) -> TextInputState {
        TextInputState {
            text: text.to_string(),
            selection: TextSpan {
                start: text.len(),
                end: text.len(),
            },
            compose_region: None,
        }
    }

    /// Mirrors the soft keyboard and the focused text field (see the module). On the main
    /// thread (`NonSendMarker`), the one winit reads the activity's input on: GameTextInput's
    /// state has no lock. After the focused keys are dispatched, so that an edit Bevy made of a
    /// key this frame (a hardware keyboard's Backspace) comes before the keyboard's text, which
    /// already holds it.
    pub(super) fn mirror_soft_keyboard(
        _main_thread: NonSendMarker,
        focus: Res<InputFocus>,
        mut fields: Query<&mut EditableText>,
        window: Query<Entity, With<PrimaryWindow>>,
        touches: Res<Touches>,
        mut keys: ResMut<Messages<KeyboardInput>>,
        mut mirror: Local<Mirror>,
    ) {
        let Some(app) = bevy::android::ANDROID_APP.get() else {
            return;
        };
        let Mirror {
            keys: cursor,
            since_enter,
            ..
        } = &mut *mirror;
        *since_enter = since_enter.saturating_add(1);
        if cursor
            .read(&keys)
            .any(|key| key.key_code == KeyCode::Enter && key.state == ButtonState::Pressed)
        {
            *since_enter = 0;
        }

        let focused = focus.get().filter(|entity| fields.contains(*entity));
        if focused != mirror.field {
            mirror.field = focused;
            match focused {
                Some(field) => {
                    let value = fields
                        .get(field)
                        .map(|text| text.value().to_string())
                        .unwrap_or_default();
                    app.set_text_input_state(state_of(&value));
                    mirror.keyboard = value;
                    // asked for explicitly: winit's request is an implicit one, which some
                    // keyboards pass over
                    app.show_soft_input(false);
                }
                // winit hides only a keyboard shown implicitly
                None => app.hide_soft_input(false),
            }
            return;
        }
        let Some(field) = focused else {
            return;
        };
        // a touch while a field has the focus: the keyboard, closed by Back, opens again
        if touches.any_just_pressed() {
            app.show_soft_input(false);
        }
        let Ok(mut text) = fields.get_mut(field) else {
            return;
        };
        let keyboard = app.text_input_state().text;
        if keyboard != mirror.keyboard {
            // the player typed: the field takes the keyboard's text, less what no field holds
            // (`from_keyboard`)
            let (value, submitted) = super::from_keyboard(&keyboard);
            if text.value().to_string() != value {
                set_text(&mut text, &value);
            }
            if value == keyboard {
                mirror.keyboard = keyboard;
            } else {
                // the keyboard drops it too, or its next edit would bring it back
                app.set_text_input_state(state_of(&value));
                mirror.keyboard = value;
            }
            if submitted {
                // Done closes the keyboard, as in any app; a touch opens it again
                app.hide_soft_input(false);
                if mirror.since_enter > ENTER_FRAMES {
                    if let Ok(window) = window.single() {
                        press_enter(&mut keys, window);
                    }
                }
            }
        } else {
            // the game wrote the field (a message sent clears it, a completion fills it): the
            // keyboard takes it, or its next edit would bring the old text back
            let value = text.value().to_string();
            if value != mirror.keyboard {
                app.set_text_input_state(state_of(&value));
                mirror.keyboard = value;
            }
        }
    }

    /// An Enter key pressed and released, as a hardware keyboard sends it: the focused field
    /// submits (`text_field::Submit`), the chat sends.
    fn press_enter(keys: &mut Messages<KeyboardInput>, window: Entity) {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            keys.write(KeyboardInput {
                key_code: KeyCode::Enter,
                logical_key: Key::Enter,
                state,
                text: None,
                repeat: false,
                window,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_key_writes_into_the_keyboards_text_stays_out_of_the_field() {
        // End or Ctrl before the letters typed, as `adb shell input` or a hardware keyboard sends
        // them: GameTextInput writes a `\0` for a key with no character
        let (value, submitted) = from_keyboard("New world 2\u{0}Rec\t\u{200B}");
        assert_eq!(value, "New world 2Rec");
        assert!(!submitted);
        assert!(crate::ui::menus::worlds::check_world_name(&value, &[]).is_ok());
    }

    #[test]
    fn the_keyboards_enter_submits_the_text_without_its_new_line() {
        let (value, submitted) = from_keyboard("Alex\n");
        assert_eq!(value, "Alex");
        assert!(submitted);
        // letters of every script stay
        assert_eq!(from_keyboard("Élise 李").0, "Élise 李");
    }
}
