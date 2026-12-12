//! A word to Claude without opening its drawer: its key (`GameAction::TalkToClaude`) opens a field
//! at the foot of the screen, over the hotbar, under a line that says what the player aims at
//! and how far. Enter sends the message to Claude as `/claude` would, Escape closes; the world
//! goes on behind, as with the chat.
//!
//! The server takes where the player stands and aims as it receives the message (its anchor,
//! `server::agent::threads::Anchor`), the place the line shows.

use bevy::{
    input_focus::{FocusCause, InputFocus},
    prelude::*,
    text::EditableText,
};
use bevy_renet::RenetClient;
use shared::claude::{ClaudeOrder, MAIN_THREAD, MESSAGE_CHARS};
use shared::players::ViewMode;
use shared::world::raycast::raycast_colliding_face;

use super::{send_order, text, Words};
use crate::camera::CameraController;
use crate::i18n::{item_name, tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::session::SessionOrigin;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::hotbar::{item_name_band, Hotbar};
use crate::ui::hud::UIMode;
use crate::ui::theme;
use crate::ui::widgets::text_field::{self, spawn_text_field, Cancel, Submit, TextField};
use crate::world::ClientWorldMap;

/// As far as the server looks for what the player aims at (`api::TARGET_REACH`).
const REACH: f32 = 96.0;

/// The field that writes to Claude, over the hotbar.
#[derive(Component)]
pub struct AskBar {
    /// The line of what the player aims at.
    context: Entity,
}

/// The input of that field.
#[derive(Component)]
pub struct AskField;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (open_ask.after(GameSet::UiMode), show_context)
            .chain()
            .run_if(in_state(GameState::Game)),
    );
}

/// The key opens the field over the game, in a world of the player's own.
#[allow(clippy::too_many_arguments)]
fn open_ask(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Option<Res<UIMode>>,
    origin: Option<Res<SessionOrigin>>,
    bars: Query<(), With<AskBar>>,
    hotbar: Option<Single<Entity, With<Hotbar>>>,
    mut focus: ResMut<InputFocus>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    if !bars.is_empty() || !is_action_just_pressed(GameAction::TalkToClaude, &keys, &key_map) {
        return;
    }
    // Claude plays in the worlds of this computer only, and over the game alone
    let own_world = origin.as_deref().is_none_or(SessionOrigin::is_world);
    if !own_world || ui_mode.is_none_or(|mode| *mode != UIMode::Closed) {
        return;
    }
    let Some(hotbar) = hotbar else {
        return;
    };
    let input = spawn_bar(&mut commands, *hotbar, &assets);
    focus.set(input, FocusCause::Navigated);
}

/// Spawns the field over `hotbar`. Returns its input.
fn spawn_bar(commands: &mut Commands, hotbar: Entity, assets: &AssetServer) -> Entity {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let bar = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                right: px(0.0),
                bottom: percent(100.0),
                // over the name of the item in hand and the line of a mod
                margin: UiRect::bottom(px(theme::space_s() + 2.0 * item_name_band())),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                padding: UiRect::all(px(theme::space_s())),
                border: UiRect::left(px(2.0)),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(0.92)),
            BorderColor::all(theme::accent()),
            DespawnOnExit(GameState::Game),
            ChildOf(hotbar),
        ))
        .id();
    let context = commands
        .spawn((
            text("", font.clone(), theme::font_s() * 0.85, theme::muted()),
            TextLayout::linebreak(LineBreak::NoWrap),
            ChildOf(bar),
        ))
        .id();
    let placeholder = tr("claude.panel.write_claude");
    let field = spawn_text_field(
        commands,
        &TextField {
            label: placeholder,
            placeholder,
            max_characters: Some(MESSAGE_CHARS),
            font,
            font_size: theme::font_s(),
            reserve_error: false,
        },
    );
    commands.entity(field.root).insert(ChildOf(bar));
    commands.entity(bar).insert(AskBar { context });
    commands
        .entity(field.input)
        .insert(AskField)
        .observe(
            |submit: On<Submit>,
             mut fields: Query<&mut EditableText, With<AskField>>,
             mut client: Option<ResMut<RenetClient>>,
             mut closing: Closing| {
                let Ok(mut text) = fields.get_mut(submit.entity) else {
                    return;
                };
                let message = text.value().to_string().trim().to_string();
                text_field::set_text(&mut text, "");
                if !message.is_empty() {
                    let order = ClaudeOrder::Tell {
                        thread: MAIN_THREAD,
                        message,
                    };
                    send_order(client.as_deref_mut(), &order);
                }
                closing.close();
            },
        )
        .observe(|_: On<Cancel>, mut closing: Closing| closing.close());
    field.input
}

/// What closing the field takes.
#[derive(bevy::ecs::system::SystemParam)]
struct Closing<'w, 's> {
    bars: Query<'w, 's, Entity, With<AskBar>>,
    focus: ResMut<'w, InputFocus>,
    commands: Commands<'w, 's>,
}

impl Closing<'_, '_> {
    fn close(&mut self) {
        for bar in &self.bars {
            self.commands.entity(bar).despawn();
        }
        // back to the game
        self.focus.clear();
    }
}

/// What the player aims at, as the server will see it, in words: the block and how far.
pub fn aimed(world_map: &ClientWorldMap, eye: &Transform, view_mode: ViewMode) -> String {
    let look = view_mode.look(eye);
    let hit = raycast_colliding_face(
        &world_map.blocks,
        look.translation,
        look.forward().as_vec3(),
        REACH,
    );
    let Some((at, point, _)) = hit else {
        return tr("claude.ask.no_aim").to_string();
    };
    let block = world_map.blocks.get_block(at);
    let name = block
        .and_then(|block| block.id.picked_item())
        .map(item_name)
        .unwrap_or_else(|| tr("claude.ask.a_block"));
    let distance = point.distance(look.translation).round() as i64;
    trf(
        "claude.ask.aim",
        &[("block", &name), ("distance", &distance)],
    )
}

/// Keeps the line over the field on what the player aims at.
fn show_context(
    bars: Query<&AskBar>,
    world_map: Res<ClientWorldMap>,
    eye: Query<&Transform, With<CameraController>>,
    view_mode: Res<ViewMode>,
    mut texts: Words,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    for bar in &bars {
        texts.set(bar.context, &aimed(&world_map, eye, *view_mode));
    }
}
