//! The buttons of the touch controls, drawn over the game while the fingers play: the joystick
//! where the left thumb lands, Jump and Sneak at the bottom right, the inventory beside the
//! hotbar, the chat, the pause and a group of the less used actions at the top, the spell wheel
//! while a staff is in hand, and a close button over the open inventory, which has none of its
//! own. Sized from the height of the window, so that they keep their size on a phone.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode, camera::visibility::VisibilitySystems, prelude::*, ui::UiSystems,
};

use super::controls::Fingers;
use super::gesture::STICK_RADIUS_VH;
use super::Mode;
use crate::i18n::tr;
use crate::input::data::GameAction;
use crate::state::GameState;
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::corner::TopRightColumn;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::{setup_inventory, InventoryRoot, SpawnHud};
use crate::ui::theme;
use crate::ui::widgets::slot::slot_node;

/// The side of Jump, the largest button, in % of the window's height.
const BIG_VH: f32 = 15.0;
/// The side of Sneak and of the spell wheel.
const BUTTON_VH: f32 = 13.0;
/// The side of the buttons at the top.
const SMALL_VH: f32 = 10.0;
/// The room between the buttons and the edges of the window.
const EDGE_VH: f32 = 4.0;
/// The room between two buttons.
const GAP_VH: f32 = 2.0;
/// The side of the knob of the joystick.
const KNOB_VH: f32 = 9.0;
/// How opaque the buttons are: the world shows through.
const BUTTON_ALPHA: f32 = 0.45;

/// A button of the touch controls, and what it does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchButton {
    /// Jumps, held; flies up in flight. Tapped twice, it flies, as the key does.
    Jump,
    /// Sneaks, a tap on and a tap off on foot; flies down while held in flight.
    Sneak,
    Inventory,
    Chat,
    Pause,
    /// Opens and closes the group of Drop, Swap hands and View.
    More,
    Drop,
    SwapHands,
    View,
    /// Holds the spell wheel open, while a staff is in hand.
    SpellWheel,
    /// The active accessory, held: its slot beside the hotbar is the button.
    Accessory,
    /// Closes the open inventory, as Escape does.
    Close,
}

/// How a button presses the key of its action.
pub(super) enum Press {
    /// Down while the finger is.
    Held(GameAction),
    /// For a frame, when the finger lands.
    Tap(GameAction),
    /// Something of the touch controls themselves (`Fingers`).
    Own,
}

impl TouchButton {
    pub(super) fn press(self) -> Press {
        use GameAction as A;
        match self {
            Self::Jump => Press::Held(A::Jump),
            Self::SpellWheel => Press::Held(A::SpellWheel),
            Self::Accessory => Press::Held(A::UseAccessory),
            Self::Inventory => Press::Tap(A::ToggleInventory),
            Self::Chat => Press::Tap(A::OpenChat),
            Self::Pause | Self::Close => Press::Tap(A::Escape),
            Self::Drop => Press::Tap(A::Drop),
            Self::SwapHands => Press::Tap(A::SwapHands),
            Self::View => Press::Tap(A::ToggleViewMode),
            Self::Sneak | Self::More => Press::Own,
        }
    }

    /// The key of its name in the language files.
    fn label(self) -> &'static str {
        match self {
            Self::Jump => "touch.jump",
            Self::Sneak => "touch.sneak",
            Self::Inventory => "touch.inventory",
            Self::Chat => "touch.chat",
            Self::Pause => "touch.pause",
            Self::More => "touch.more",
            Self::Drop => "touch.drop",
            Self::SwapHands => "touch.swap_hands",
            Self::View => "touch.view",
            Self::SpellWheel => "touch.spell_wheel",
            Self::Accessory => "touch.accessory",
            Self::Close => "touch.close",
        }
    }

    /// The buttons of the group that More opens.
    const MORE: [Self; 3] = [Self::Drop, Self::SwapHands, Self::View];
}

/// The ring of the joystick, and its knob.
#[derive(Component)]
pub struct StickRing;
#[derive(Component)]
struct StickKnob;

/// The row of the buttons at the top, beside the minimap.
#[derive(Component)]
struct TopRow;

/// The glyph of More: `+`, or `×` while its group is open.
#[derive(Component)]
struct MoreGlyph;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(SpawnHud, spawn_touch_overlay.after(setup_inventory))
        .add_systems(
            PostUpdate,
            (show_touch_buttons, place_the_stick, place_the_top_row)
                .before(UiSystems::Layout)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(GameState::Game)),
        );
}

/// The look of a round button: translucent, with a light rim.
fn round(side: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: vh(side),
        height: vh(side),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        border: UiRect::all(px(theme::bevel_width())),
        border_radius: BorderRadius::MAX,
        ..default()
    }
}

/// A button of the touch controls: hidden until `show_touch_buttons` shows it, and not pickable,
/// the fingers being followed by `controls`.
fn button(kind: TouchButton, node: Node) -> impl Bundle {
    (
        kind,
        Name::new(format!("Touch {kind:?}")),
        AccessibilityNode(accesskit::Node::new(Role::Button)),
        AccessibleLabel::new(tr(kind.label())),
        node,
        BackgroundColor(theme::panel().with_alpha(BUTTON_ALPHA)),
        BorderColor::all(theme::bevel_hi().with_alpha(BUTTON_ALPHA * 1.5)),
        Pickable::IGNORE,
        Visibility::Hidden,
    )
}

/// A glyph of `font`, `size` % of the window's height.
fn glyph(text: &str, font: &Handle<Font>, size: f32) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font: font.clone().into(),
            font_size: vh(size).into(),
            ..default()
        },
        TextColor(theme::text()),
        Pickable::IGNORE,
    )
}

/// A plain node of `width` by `height` % of the window's height, in the colour of the text.
fn bar(width: f32, height: f32) -> impl Bundle {
    (
        Node {
            width: vh(width),
            height: vh(height),
            ..default()
        },
        BackgroundColor(theme::text()),
        Pickable::IGNORE,
    )
}

/// Spawns the buttons of the touch controls, hidden, with the HUD: the inventory's at the left
/// of the hotbar, the others over the whole window.
pub fn spawn_touch_overlay(
    mut commands: Commands,
    assets: Res<AssetServer>,
    hotbar: Query<Entity, With<Hotbar>>,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let glyphs: Handle<Font> = assets.load(MONO_FONT_PATH);
    let root = commands
        .spawn((
            Name::new("Touch controls"),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            // over the HUD, under the dialogs, which hide it
            GlobalZIndex(1),
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
        ))
        .id();

    commands.spawn((
        StickRing,
        Name::new("Touch joystick"),
        Node {
            border_radius: BorderRadius::MAX,
            ..round(STICK_RADIUS_VH * 2.0)
        },
        BackgroundColor(theme::panel().with_alpha(BUTTON_ALPHA / 2.0)),
        BorderColor::all(theme::bevel_hi().with_alpha(BUTTON_ALPHA)),
        Pickable::IGNORE,
        Visibility::Hidden,
        ChildOf(root),
        children![(
            StickKnob,
            Node {
                position_type: PositionType::Absolute,
                width: vh(KNOB_VH),
                height: vh(KNOB_VH),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(theme::text().with_alpha(BUTTON_ALPHA)),
            Pickable::IGNORE,
        )],
    ));

    let at = |right: f32, bottom: f32, side: f32| Node {
        right: vh(right),
        bottom: vh(bottom),
        ..round(side)
    };
    commands.spawn((
        button(TouchButton::Jump, at(EDGE_VH, EDGE_VH + GAP_VH, BIG_VH)),
        ChildOf(root),
        children![glyph("▲", &glyphs, BIG_VH * 0.4)],
    ));
    commands.spawn((
        button(
            TouchButton::Sneak,
            at(EDGE_VH + BIG_VH + GAP_VH, EDGE_VH, BUTTON_VH),
        ),
        ChildOf(root),
        children![glyph("▼", &glyphs, BUTTON_VH * 0.4)],
    ));
    commands.spawn((
        button(
            TouchButton::SpellWheel,
            at(
                EDGE_VH + (BIG_VH - BUTTON_VH) / 2.0,
                EDGE_VH + GAP_VH * 2.0 + BIG_VH,
                BUTTON_VH,
            ),
        ),
        ChildOf(root),
        children![glyph("◎", &glyphs, BUTTON_VH * 0.45)],
    ));
    commands.spawn((
        button(
            TouchButton::Close,
            Node {
                left: vh(EDGE_VH),
                top: vh(EDGE_VH),
                ..round(SMALL_VH)
            },
        ),
        // over the open inventory
        GlobalZIndex(10),
        ChildOf(root),
        children![glyph("×", &glyphs, SMALL_VH * 0.5)],
    ));

    // The row at the top: More, Chat, Pause, its right end placed by `place_the_top_row`
    let row = commands
        .spawn((
            TopRow,
            Node {
                position_type: PositionType::Absolute,
                top: vh(EDGE_VH),
                right: vh(EDGE_VH),
                column_gap: vh(GAP_VH),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    let in_row = || Node {
        position_type: PositionType::Relative,
        ..round(SMALL_VH)
    };
    let more = commands
        .spawn((
            button(TouchButton::More, in_row()),
            ChildOf(row),
            children![(MoreGlyph, glyph("+", &glyphs, SMALL_VH * 0.5))],
        ))
        .id();
    commands.spawn((
        button(TouchButton::Chat, in_row()),
        ChildOf(row),
        children![(
            // a bubble
            Node {
                width: vh(SMALL_VH * 0.5),
                height: vh(SMALL_VH * 0.36),
                border: UiRect::all(px(theme::bevel_width())),
                border_radius: BorderRadius::all(vh(1.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BorderColor::all(theme::text()),
            Pickable::IGNORE,
            children![glyph("…", &glyphs, SMALL_VH * 0.3)],
        )],
    ));
    commands.spawn((
        button(
            TouchButton::Pause,
            Node {
                column_gap: vh(SMALL_VH * 0.14),
                ..in_row()
            },
        ),
        ChildOf(row),
        children![
            bar(SMALL_VH * 0.14, SMALL_VH * 0.42),
            bar(SMALL_VH * 0.14, SMALL_VH * 0.42)
        ],
    ));
    // The group of More, a column of named buttons under it
    for (rank, kind) in TouchButton::MORE.into_iter().enumerate() {
        commands.spawn((
            button(
                kind,
                Node {
                    position_type: PositionType::Absolute,
                    top: vh(SMALL_VH + GAP_VH + rank as f32 * (SMALL_VH * 0.8 + GAP_VH)),
                    left: px(0),
                    height: vh(SMALL_VH * 0.8),
                    min_width: vh(SMALL_VH * 2.2),
                    padding: UiRect::horizontal(vh(GAP_VH)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(px(theme::bevel_width())),
                    border_radius: BorderRadius::all(vh(SMALL_VH * 0.4)),
                    ..default()
                },
            ),
            ChildOf(more),
            children![glyph(tr(kind.label()), &font, SMALL_VH * 0.28)],
        ));
    }

    // The inventory at the left end of the hotbar, as the active accessory is at its right
    if let Ok(hotbar) = hotbar.single() {
        commands.spawn((
            button(
                TouchButton::Inventory,
                Node {
                    position_type: PositionType::Absolute,
                    right: percent(100.),
                    bottom: px(0.),
                    margin: UiRect::right(px(theme::space_m())),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(px(theme::bevel_width())),
                    border_radius: BorderRadius::all(px(theme::space_s())),
                    ..slot_node()
                },
            ),
            ChildOf(hotbar),
            children![glyph("•••", &font, 3.5)],
        ));
    }
}

/// Shows the buttons of the touch controls that are of use now, and lights those a finger holds
/// and Sneak while it is on.
#[allow(clippy::type_complexity)]
fn show_touch_buttons(
    fingers: Res<Fingers>,
    ring: Option<Res<crate::spells::Ring>>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<TouchButton>)>,
    mut buttons: Query<
        (
            &TouchButton,
            &mut Visibility,
            &mut BorderColor,
            &mut BackgroundColor,
        ),
        Without<InventoryRoot>,
    >,
    mut more_glyph: Query<&mut Text, With<MoreGlyph>>,
) {
    let playing = fingers.mode() == Mode::Play;
    let inventory_open = inventory
        .single()
        .is_ok_and(|visibility| *visibility == Visibility::Visible);
    let staff = ring.is_some_and(|ring| ring.staff_held());
    for (kind, mut visibility, mut border, mut background) in &mut buttons {
        let shown = match kind {
            TouchButton::Close => fingers.mode() == Mode::Dialog && inventory_open,
            TouchButton::SpellWheel => playing && staff,
            TouchButton::Drop | TouchButton::SwapHands | TouchButton::View => {
                playing && fingers.more_open()
            }
            _ => playing,
        };
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let lit = fingers.holds(*kind) || (*kind == TouchButton::More && fingers.more_open());
        let on = *kind == TouchButton::Sneak && fingers.sneaking();
        let rim = if lit || on {
            theme::accent()
        } else {
            theme::bevel_hi().with_alpha(BUTTON_ALPHA * 1.5)
        };
        let fill = if on {
            theme::accent_lo().with_alpha(BUTTON_ALPHA * 1.5)
        } else {
            theme::panel().with_alpha(BUTTON_ALPHA)
        };
        if border.top != rim {
            *border = BorderColor::all(rim);
        }
        background.set_if_neq(BackgroundColor(fill));
    }
    let more = if fingers.more_open() { "×" } else { "+" };
    for mut text in &mut more_glyph {
        if text.0 != more {
            text.0 = more.to_string();
        }
    }
}

/// Places the joystick under the thumb that holds it, its knob where the thumb is, or faintly at
/// the bottom left, where it waits for the thumb.
fn place_the_stick(
    fingers: Res<Fingers>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    ui_scale: Res<UiScale>,
    mut ring: Query<(&mut Node, &mut Visibility, &mut BackgroundColor), With<StickRing>>,
    mut knob: Query<&mut Node, (With<StickKnob>, Without<StickRing>)>,
) {
    let (Ok(window), Ok((mut node, mut visibility, mut background)), Ok(mut knob)) =
        (window.single(), ring.single_mut(), knob.single_mut())
    else {
        return;
    };
    let shown = fingers.mode() == Mode::Play;
    visibility.set_if_neq(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !shown {
        return;
    }
    let height = window.height();
    let radius = STICK_RADIUS_VH / 100.0 * height;
    let rest = Vec2::new(
        (EDGE_VH * 2.0) / 100.0 * height + radius,
        height - (EDGE_VH * 2.0) / 100.0 * height - radius,
    );
    let (centre, thumb, alpha) = match fingers.stick() {
        Some((centre, thumb)) => (centre, thumb, BUTTON_ALPHA),
        None => (rest, rest, BUTTON_ALPHA / 3.0),
    };
    let offset = (thumb - centre).clamp_length_max(radius);
    let knob_radius = KNOB_VH / 200.0 * height;
    let scale = ui_scale.0.max(0.01);
    let (left, top) = (
        px((centre.x - radius) / scale),
        px((centre.y - radius) / scale),
    );
    if node.left != left || node.top != top {
        node.left = left;
        node.top = top;
    }
    let (knob_left, knob_top) = (
        px((radius + offset.x - knob_radius) / scale),
        px((radius + offset.y - knob_radius) / scale),
    );
    if knob.left != knob_left || knob.top != knob_top {
        knob.left = knob_left;
        knob.top = knob_top;
    }
    background.set_if_neq(BackgroundColor(theme::panel().with_alpha(alpha)));
}

/// Puts the row at the top at the left of the column of the minimap, whatever its width.
fn place_the_top_row(
    column: Query<&ComputedNode, With<TopRightColumn>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    ui_scale: Res<UiScale>,
    mut row: Query<&mut Node, With<TopRow>>,
) {
    let (Ok(window), Ok(mut row)) = (window.single(), row.single_mut()) else {
        return;
    };
    // the column stands 1 % of the width from the right edge
    let column = column.single().map_or(0.0, |column| {
        column.size().x * column.inverse_scale_factor() * ui_scale.0
    });
    let right = px(
        (window.width() * 0.01 + column + EDGE_VH / 100.0 * window.height()) / ui_scale.0.max(0.01),
    );
    if row.right != right {
        row.right = right;
    }
}
