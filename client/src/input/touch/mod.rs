//! The touch controls, for a phone or a tablet: the game played with the fingers alone.
//!
//! The game reads its actions through the keys the `KeyMap` binds them to, the mouse buttons and
//! the motion of the mouse. The fingers press the same keys and buttons and move the same mouse
//! (`controls`), so that every system of the game reads a finger as it reads a keyboard and a
//! mouse, and the buttons drawn over the game (`overlay`) show what they can press. In a dialog,
//! one finger is the mouse; over a list, a finger scrolls it.
//!
//! `ActiveInput` says whether the fingers or the keyboard and the mouse play: the touch controls
//! and the touch wording of the hints show while the fingers do, and the cursor is never locked.

mod controls;
pub mod gesture;
pub mod overlay;

use bevy::{
    camera::visibility::VisibilitySystems,
    input::{
        keyboard::KeyboardInput,
        mouse::MouseButtonInput,
        touch::{TouchInput, TouchPhase},
        ButtonState, InputSystems,
    },
    picking::PickingSystems,
    prelude::*,
};

use crate::platform::TOUCH_FIRST;
use crate::state::{GameState, KeyMap};
use crate::ui::hud::inventory::UseAccessoryKey;
use crate::ui::hud::item_browser::ModeFooter;
use crate::ui::hud::UIMode;
use crate::ui::widgets::hints::HintBar;
use crate::ui::widgets::slot::SlotNumber;

pub use controls::Fingers;

/// What the player plays with now: the fingers, or the keyboard and the mouse.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveInput {
    Touch,
    KeyboardMouse,
}

impl Default for ActiveInput {
    /// The fingers on a device played with them first (`platform::TOUCH_FIRST`).
    fn default() -> Self {
        if TOUCH_FIRST {
            Self::Touch
        } else {
            Self::KeyboardMouse
        }
    }
}

impl ActiveInput {
    pub fn is_touch(self) -> bool {
        self == Self::Touch
    }
}

/// The touch controls stay on whatever is pressed: `--touch` on the command line, to try them
/// with a touchscreen or a mouse on a computer.
#[derive(Resource)]
pub struct TouchForced;

/// Where the finger that plays the mouse in a dialog is, or was last, in logical pixels of the
/// window: what follows the cursor (the stack held, a tooltip) follows it. `None` while the
/// keyboard and the mouse play. The window's own cursor is not moved: the windowing system would
/// be asked to move the pointer of the mouse, which a phone has not.
#[derive(Resource, Default, Debug)]
pub struct TouchCursor(pub Option<Vec2>);

/// The cursor of `window`, in logical pixels, or the finger that plays it (`TouchCursor`).
pub fn cursor_position(window: &Window, touch: Option<&TouchCursor>) -> Option<Vec2> {
    touch
        .and_then(|touch| touch.0)
        .or_else(|| window.cursor_position())
}

/// The keys that name actions in the labels of the interface: those of `key_map` while the
/// keyboard plays, none while the fingers do, which press no key.
pub fn shown_keys<'a>(key_map: &'a KeyMap, active: Option<&ActiveInput>) -> &'a KeyMap {
    static NO_KEYS: KeyMap = KeyMap {
        map: std::collections::BTreeMap::new(),
    };
    if active.is_some_and(|active| active.is_touch()) {
        &NO_KEYS
    } else {
        key_map
    }
}

/// Plays the game with the fingers: `ActiveInput`, the fingers, the buttons over the game, and
/// the hints of the keys hidden while the fingers play.
pub fn touch_plugin(app: &mut App) {
    app.init_resource::<ActiveInput>()
        .init_resource::<TouchCursor>()
        .init_resource::<Fingers>()
        .add_systems(
            PreUpdate,
            (switch_active_input, controls::drive_fingers)
                .chain()
                .after(InputSystems)
                // the mouse a finger moves in a dialog is picked in the same frame
                .before(PickingSystems::ProcessInput),
        )
        .add_systems(
            PostUpdate,
            hide_key_hints
                // the dialogs show the bars of the screens again when they close: the fingers
                // hide them after
                .after(crate::ui::widgets::dialog::ScreenHintsSystems)
                .before(VisibilitySystems::VisibilityPropagate),
        );
    overlay::plugin(app);
}

/// Starts the touch controls whatever is pressed (`--touch`).
pub fn force_touch(app: &mut App) {
    app.insert_resource(ActiveInput::Touch)
        .insert_resource(TouchForced);
}

/// The fingers play from their first touch, the keyboard and the mouse from a key or a button
/// pressed. Not the keys typed into a text field, which a phone's keyboard on screen types, nor
/// Escape and the Back key, which a phone's back button sends.
fn switch_active_input(
    mut active: ResMut<ActiveInput>,
    forced: Option<Res<TouchForced>>,
    mut touches: MessageReader<TouchInput>,
    mut keys: MessageReader<KeyboardInput>,
    mut buttons: MessageReader<MouseButtonInput>,
    ui_mode: Option<Res<UIMode>>,
    mut cursor: ResMut<TouchCursor>,
) {
    let touched = touches
        .read()
        .any(|touch| touch.phase == TouchPhase::Started);
    let typing = ui_mode.is_some_and(|mode| *mode == UIMode::Typing);
    let key = keys.read().any(|key| {
        key.state == ButtonState::Pressed
            && !key.repeat
            && !typing
            && !matches!(key.key_code, KeyCode::Escape | KeyCode::BrowserBack)
    });
    let clicked = buttons
        .read()
        .any(|button| button.state == ButtonState::Pressed);
    let now = if touched || forced.is_some() {
        ActiveInput::Touch
    } else if key || clicked {
        ActiveInput::KeyboardMouse
    } else {
        *active
    };
    active.set_if_neq(now);
    if !now.is_touch() && cursor.0.is_some() {
        cursor.0 = None;
    }
}

/// Hides the hints that name keys while the fingers play: the bars of key hints at the foot of
/// the screens, the digits of the hotbar, the key of the active accessory and the clicks of the
/// item browser. While the keyboard plays, the hint bars are the dialogs' to show or hide
/// (`dialog::ScreenHintsSystems`, before): the others show again.
#[allow(clippy::type_complexity)]
fn hide_key_hints(
    active: Res<ActiveInput>,
    mut hints: Query<
        (&mut Visibility, Has<HintBar>),
        Or<(
            With<HintBar>,
            With<SlotNumber>,
            With<UseAccessoryKey>,
            With<ModeFooter>,
        )>,
    >,
) {
    let touch = active.is_touch();
    for (mut visibility, hint_bar) in &mut hints {
        if touch {
            visibility.set_if_neq(Visibility::Hidden);
        } else if !hint_bar {
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
}

/// The state the touch controls are in, from the game's: where a finger plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// The keyboard and the mouse play.
    #[default]
    Off,
    /// In the game, no dialog open: the joystick, the look and the buttons.
    Play,
    /// In the game, a dialog open or a text field typed into: a finger is the mouse.
    Dialog,
    /// Out of the game: picking takes the taps, a finger scrolls the lists.
    Menu,
}

impl Mode {
    fn of(active: ActiveInput, state: Option<&State<GameState>>, ui_mode: Option<&UIMode>) -> Self {
        if !active.is_touch() {
            return Self::Off;
        }
        match (state.map(State::get), ui_mode) {
            (Some(GameState::Game), Some(UIMode::Closed)) => Self::Play,
            (Some(GameState::Game), _) => Self::Dialog,
            _ => Self::Menu,
        }
    }
}
