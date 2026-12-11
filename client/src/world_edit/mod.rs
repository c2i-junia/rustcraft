//! The Architect mode: the world edit of the operators in Creative (`shared::world::world_edit`,
//! the server's `world_edit`, the study in `docs/rfcs/world-edit.md`). Its key (Tab) turns it on
//! and off.
//!
//! Two clicks draw a box on the plane of the face clicked first, which the wheel thickens: the
//! right button builds it with the block in hand, the left one carves it, either with Alt held
//! selects it. Once drawn, the box is the selection, whose sides the wheel pushes and pulls where
//! the aim meets them. Alt and a letter, as the player's layout prints it, acts on the selection:
//! Z undo, Y redo, F fill, D (or Delete) clear, R replace the block aimed at, C copy, X cut,
//! V paste, E stack, S the shape, H the fill, M the mask, B the hotbar mix, A the air of a paste,
//! P the blueprints (`library`), Q drop the selection. The mode takes the mouse buttons and those
//! keys from the game while it is on (`take_input`): nothing is broken, placed or used with them.

mod gesture;
mod library;
mod view;

#[cfg(test)]
pub(crate) use library::Library;
#[cfg(test)]
pub(crate) use view::ArchitectPanel;

use std::collections::HashSet;

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseWheel;
use bevy::input::{ButtonState, InputSystems};
use bevy::prelude::*;
use bevy_renet::RenetClient;
use shared::features::FeatureCodec;
use shared::messages::ClientToServerMessage;
use shared::players::game_mode::GameMode;
use shared::players::{Inventory, Player, ViewMode};
use shared::world::world_edit::{
    may_put, EditBox, EditKind, EditNews, EditOrder, EditRefusal, Fill, Mask, Material, Shape,
    MAX_EDIT_CELLS, MAX_STACK, WORLD_EDIT_FEATURE,
};
use shared::world::{
    aim_ray, raycast_far, BlockData, BlockDirection, FaceDirectionExt, ItemType, RaycastResponse,
};
use shared::GameFolderPaths;

use self::gesture::{
    aimed_side, dominant_step, paste_area, stack_copies, Drawing, Tool, PLANE_REACH,
};
use crate::camera::CameraController;
use crate::constants::MAX_HOTBAR_SLOTS;
use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::{IncomingFeatureMessage, SendGameMessageExtension};
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::load_font;
use crate::ui::hud::hotbar::{select_hotbar_slot_with_wheel, Hotbar};
use crate::ui::hud::UIMode;
use crate::ui::menus::settings::controls::key_label;
use crate::ui::widgets::scroll::scroll_steps;
use crate::ui::widgets::toast::{show_toast, ToastKind};
use crate::world::ClientWorldMap;

/// How many blocks a notch of the wheel moves with Ctrl held.
const FAST_NOTCH: i32 = 8;

/// What the clicks of the mode do besides drawing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    /// Two clicks draw a box.
    #[default]
    Draw,
    /// The clipboard follows the aim: the right button puts it, the wheel turns it.
    Paste { turns: u8 },
    /// Copies of the selection line up where the player looks: the right button lays them, the
    /// wheel counts them.
    Stack { count: u16 },
}

/// The Architect mode of the local player: on or not, what it draws, selects and holds.
#[derive(Resource, Default)]
pub struct Architect {
    pub on: bool,
    /// Whether the server lets the player edit the world: an operator (`EditNews::Access`).
    pub access: bool,
    pub mode: Mode,
    /// The drawing under way, and the button that finishes it.
    pub drawing: Option<(Drawing, MouseButton)>,
    pub selection: Option<EditBox>,
    pub shape: Shape,
    pub fill: Fill,
    /// What a fill may change: every cell, the empty ones, or those holding a block.
    pub mask: Mask,
    /// Builds with every block of the hotbar mixed, rather than the one in hand.
    pub mix: bool,
    /// Whether a paste leaves what is there where the clipboard holds air, rather than laying
    /// that air too: an exact copy, the default.
    pub skip_air: bool,
    /// The size of the box the clipboard holds, once something was copied.
    pub clipboard: Option<IVec3>,
    /// The edits the player may undo and redo, as the server last told.
    pub undo: u16,
    pub redo: u16,
    /// The progress of an edit under way: cells gone through of all.
    pub working: Option<(u64, u64)>,
    /// The block the aim is on and the face it meets, within the mode's reach.
    pub aim: Option<(IVec3, IVec3)>,
    /// The side of the selection the aim meets, which the wheel pushes and pulls.
    pub aimed_side: Option<IVec3>,
    /// The boxes a paste or a stack would fill, where the aim is now.
    pub ghosts: Vec<EditBox>,
    /// Whether the wheel is the mode's this frame, not the hotbar's.
    wheel: bool,
    /// Whether the library of the blueprints was asked for (Alt+P).
    library: bool,
    /// The blueprints asked of the server to be kept, by name, until their text comes.
    saving: Vec<String>,
}

impl Architect {
    /// Whether the mouse wheel draws, pushes or turns, rather than selecting a hotbar slot.
    pub fn takes_the_wheel(&self) -> bool {
        self.on && self.wheel
    }

    fn turn_off(&mut self) {
        self.on = false;
        self.drawing = None;
        self.mode = Mode::Draw;
        self.ghosts.clear();
        self.wheel = false;
    }
}

/// The clicks and the letters the mode took from the game this frame, and the keys it holds
/// back from it until they are released.
#[derive(Resource, Default)]
struct Taken {
    clicks: Vec<(MouseButton, bool)>,
    letters: Vec<char>,
    held_back: HashSet<KeyCode>,
}

pub fn world_edit_plugin(app: &mut App) {
    app.init_resource::<Architect>()
        .init_resource::<Taken>()
        .add_plugins((view::view_plugin, library::library_plugin))
        .add_systems(OnExit(GameState::Game), reset)
        .add_systems(
            PreUpdate,
            take_input
                .after(InputSystems)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                // in every state: the access comes while the world loads
                receive_news,
                (toggle, act)
                    .chain()
                    .after(GameSet::UiMode)
                    .before(select_hotbar_slot_with_wheel)
                    .run_if(in_state(GameState::Game)),
            )
                .chain(),
        );
}

/// A new game starts with the mode off and nothing selected or copied: the server tells the
/// access anew.
fn reset(mut commands: Commands) {
    commands.insert_resource(Architect::default());
    commands.insert_resource(Taken::default());
}

/// The letter `input` types, lower case: that of the player's layout, as the key caps show it.
fn letter_of(input: &KeyboardInput) -> Option<char> {
    let single = |text: &str| {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_alphabetic() => Some(c.to_ascii_lowercase()),
            _ => None,
        }
    };
    match &input.logical_key {
        Key::Character(text) => single(text),
        _ => None,
    }
    // Alt may change the character on some systems: the name learned for the key then
    .or_else(|| single(&key_label(input.key_code)))
}

/// While the mode is on, takes the clicks of the left and right buttons from the game, and the
/// letters typed with Alt (and Delete), which it keeps from their actions until released.
fn take_input(
    architect: Res<Architect>,
    ui_mode: Res<UIMode>,
    mut keyboard: MessageReader<KeyboardInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut taken: ResMut<Taken>,
) {
    let active = architect.on && *ui_mode == UIMode::Closed;
    let alt = keys.pressed(KeyCode::AltLeft);
    for input in keyboard.read() {
        match input.state {
            ButtonState::Released => {
                taken.held_back.remove(&input.key_code);
            }
            ButtonState::Pressed if active && !input.repeat => {
                let letter = if input.key_code == KeyCode::Delete {
                    Some('d')
                } else if alt {
                    letter_of(input)
                } else {
                    None
                };
                if let Some(letter) = letter {
                    taken.letters.push(letter);
                    taken.held_back.insert(input.key_code);
                }
            }
            ButtonState::Pressed => {}
        }
    }
    for key in taken.held_back.iter() {
        keys.reset(*key);
    }
    if active {
        for button in [MouseButton::Left, MouseButton::Right] {
            if mouse.just_pressed(button) {
                taken.clicks.push((button, alt));
            }
            mouse.reset(button);
        }
    }
}

/// Reads what the server tells of the edits: the access, the progress, the outcomes, and the
/// blueprints, kept or loaded.
fn receive_news(
    mut incoming: MessageReader<IncomingFeatureMessage>,
    mut architect: ResMut<Architect>,
    paths: Res<GameFolderPaths>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    for IncomingFeatureMessage(msg) in incoming.read() {
        if msg.feature != WORLD_EDIT_FEATURE {
            continue;
        }
        let news = match EditNews::decode(msg) {
            Ok(news) => news,
            Err(err) => {
                debug!("{err}");
                continue;
            }
        };
        let told = match news {
            EditNews::Access(access) => {
                architect.access = access;
                None
            }
            EditNews::Working { done, total } => {
                architect.working = Some((done, total));
                None
            }
            EditNews::Done {
                kind,
                changed,
                undo,
                redo,
            } => {
                architect.working = None;
                architect.undo = undo;
                architect.redo = redo;
                Some((trf(done_key(kind), &[("count", &changed)]), ToastKind::Info))
            }
            EditNews::Clipboard { size } => {
                architect.clipboard = Some(size);
                None
            }
            EditNews::Blueprint { name, text } => {
                // only a blueprint asked for: a server writes no other file of the player
                let Some(asked) = architect.saving.iter().position(|asked| *asked == name) else {
                    continue;
                };
                architect.saving.remove(asked);
                let told = match library::keep(&library::folder(&paths), &name, &text) {
                    Ok(()) => (
                        trf("world_edit.blueprints.saved", &[("name", &name)]),
                        ToastKind::Info,
                    ),
                    Err(error) => (
                        trf(
                            "world_edit.blueprints.not_saved",
                            &[("name", &name), ("error", &error)],
                        ),
                        ToastKind::Error,
                    ),
                };
                show_toast(&mut commands, &told.0, told.1, load_font(&assets));
                None
            }
            EditNews::BlueprintLoaded {
                name,
                size,
                missing,
            } => {
                architect.clipboard = Some(size);
                architect.drawing = None;
                architect.mode = Mode::Paste { turns: 0 };
                let words = trf("world_edit.blueprints.loaded", &[("name", &name)]);
                show_toast(&mut commands, &words, ToastKind::Info, load_font(&assets));
                (!missing.is_empty()).then(|| {
                    let words = trf(
                        "world_edit.blueprints.missing",
                        &[("count", &missing.len()), ("names", &missing.join(", "))],
                    );
                    (words, ToastKind::Error)
                })
            }
            EditNews::Refused(refusal) => Some((refusal_words(refusal), ToastKind::Error)),
        };
        // An order of the chat is answered in the chat
        if let Some((words, kind)) = told.filter(|_| architect.on) {
            show_toast(&mut commands, &words, kind, load_font(&assets));
        }
    }
}

fn done_key(kind: EditKind) -> &'static str {
    match kind {
        EditKind::Fill => "world_edit.done.fill",
        EditKind::Clear => "world_edit.done.clear",
        EditKind::Replace => "world_edit.done.replace",
        EditKind::Copy => "world_edit.done.copy",
        EditKind::Cut => "world_edit.done.cut",
        EditKind::Paste => "world_edit.done.paste",
        EditKind::Stack => "world_edit.done.stack",
        EditKind::Undo => "world_edit.done.undo",
        EditKind::Redo => "world_edit.done.redo",
    }
}

fn refusal_words(refusal: EditRefusal) -> String {
    match refusal {
        EditRefusal::NotOperator => tr("world_edit.no_access").to_string(),
        EditRefusal::TooLarge { cells } => trf(
            "world_edit.refused.too_large",
            &[("cells", &cells), ("max", &MAX_EDIT_CELLS)],
        ),
        EditRefusal::NotLoaded => tr("world_edit.refused.not_loaded").to_string(),
        EditRefusal::WrongBlock => tr("world_edit.refused.wrong_block").to_string(),
        EditRefusal::NothingToUndo => tr("world_edit.refused.nothing_to_undo").to_string(),
        EditRefusal::NothingToRedo => tr("world_edit.refused.nothing_to_redo").to_string(),
        EditRefusal::EmptyClipboard => tr("world_edit.refused.empty_clipboard").to_string(),
        EditRefusal::Busy => tr("world_edit.refused.busy").to_string(),
        EditRefusal::WrongStack => tr("world_edit.refused.wrong_stack").to_string(),
        EditRefusal::BadBlueprint => tr("world_edit.refused.bad_blueprint").to_string(),
    }
}

/// The mode's key turns it on, for an operator in Creative, and off; leaving Creative or losing
/// the access turns it off.
fn toggle(
    (keys, key_map, ui_mode): (Res<ButtonInput<KeyCode>>, Res<KeyMap>, Res<UIMode>),
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut architect: ResMut<Architect>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let creative = player
        .single()
        .is_ok_and(|player| player.game_mode == GameMode::Creative);
    if architect.on && (!creative || !architect.access) {
        architect.turn_off();
    }
    if *ui_mode != UIMode::Closed
        || !is_action_just_pressed(GameAction::ArchitectMode, &keys, &key_map)
    {
        return;
    }
    if architect.on {
        architect.turn_off();
        return;
    }
    let refusal = if !architect.access {
        Some("world_edit.no_access")
    } else if !creative {
        Some("world_edit.creative_only")
    } else {
        None
    };
    match refusal {
        Some(key) => {
            show_toast(&mut commands, tr(key), ToastKind::Error, load_font(&assets));
        }
        None => architect.on = true,
    }
}

/// The blocks a build puts: the block in hand, or every block of the hotbar with the mix on.
fn material(architect: &Architect, inventory: &Inventory, selected: u32) -> Option<Material> {
    let block_in = |slot: u32| {
        let stack = inventory.inner.get(&slot)?;
        let ItemType::Block(id) = stack.item_type else {
            return None;
        };
        Some(BlockData::new(id, BlockDirection::Front)).filter(may_put)
    };
    if !architect.mix {
        return block_in(selected).map(Material::block);
    }
    let mut blocks: Vec<BlockData> = Vec::new();
    for block in (0..MAX_HOTBAR_SLOTS).filter_map(block_in) {
        if !blocks.contains(&block) {
            blocks.push(block);
        }
    }
    (!blocks.is_empty()).then_some(Material(blocks))
}

/// What the mode's input does this frame: the aim moves the drawing and the ghosts, the wheel
/// thickens, pushes, turns or counts, the clicks draw, paste and stack, the letters act on the
/// selection.
#[allow(clippy::too_many_arguments)]
fn act(
    mut architect: ResMut<Architect>,
    mut taken: ResMut<Taken>,
    (mut wheel, mut remainder): (MessageReader<MouseWheel>, Local<f32>),
    (keys, ui_mode, view_mode): (Res<ButtonInput<KeyCode>>, Res<UIMode>, Res<ViewMode>),
    world_map: Res<ClientWorldMap>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    camera: Query<&Transform, (With<CameraController>, Without<CurrentPlayerMarker>)>,
    (inventory, hotbar): (Res<Inventory>, Query<&Hotbar>),
    mut client: Option<ResMut<RenetClient>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let architect = &mut *architect;
    let (Ok(player), Ok(camera)) = (player.single(), camera.single()) else {
        return;
    };
    if !architect.on || *ui_mode != UIMode::Closed {
        taken.clicks.clear();
        taken.letters.clear();
        wheel.clear();
        *remainder = 0.;
        architect.wheel = false;
        return;
    }
    let look = view_mode.look(camera);
    let (origin, direction) = aim_ray(&look, &player.translation, *view_mode);
    let target = raycast_far(&world_map.blocks, &look, &player.translation, *view_mode);
    architect.aim = target.map(|target| (target.position, target.face.to_ivec3()));
    let fast = if keys.pressed(KeyCode::ControlLeft) {
        FAST_NOTCH
    } else {
        1
    };
    let notches: i32 = wheel
        .read()
        .map(|event| scroll_steps(&mut remainder, event.unit, event.y))
        .sum();

    // The wheel, and where the drawing and the ghosts stand
    architect.aimed_side = None;
    architect.ghosts.clear();
    architect.wheel = true;
    if let Some((drawing, _)) = &mut architect.drawing {
        drawing.aim(origin, direction);
        drawing.thicken(notches * fast);
    } else {
        match &mut architect.mode {
            Mode::Paste { turns } => {
                *turns = (i32::from(*turns) + notches).rem_euclid(4) as u8;
                let turns = *turns;
                if let (Some(size), Some(target)) = (architect.clipboard, &target) {
                    let cell = target.position + target.face.to_ivec3();
                    architect.ghosts.push(paste_area(cell, size, turns));
                }
            }
            Mode::Stack { count } => {
                let counted = i32::from(*count) + notches * fast;
                *count = counted.clamp(1, i32::from(MAX_STACK)) as u16;
                let count = *count;
                if let Some(selection) = architect.selection {
                    let step = dominant_step(*look.forward());
                    architect
                        .ghosts
                        .extend(stack_copies(&selection, step, count));
                }
            }
            Mode::Draw => {
                let side = architect.selection.and_then(|selection| {
                    aimed_side(&selection, origin, direction, PLANE_REACH)
                        .map(|(_, side)| (selection, side))
                });
                match side {
                    Some((selection, side)) => {
                        architect.aimed_side = Some(side);
                        if notches != 0 {
                            architect.selection = Some(selection.pushed(side, notches * fast));
                        }
                    }
                    None => architect.wheel = false,
                }
            }
        }
    }

    let selected = hotbar.single().map_or(0, |hotbar| hotbar.selected);
    let aimed = target.as_ref().map(|target| target.block.id);
    let mut orders = Vec::new();
    let mut told: Vec<&'static str> = Vec::new();
    for (button, alt) in std::mem::take(&mut taken.clicks) {
        let hand = material(architect, &inventory, selected);
        let refusal = click(architect, button, alt, target.as_ref(), hand, &mut orders);
        if let Some((drawing, _)) = &mut architect.drawing {
            drawing.aim(origin, direction);
        }
        told.extend(refusal);
    }
    for letter in std::mem::take(&mut taken.letters) {
        let hand = material(architect, &inventory, selected);
        told.extend(letter_order(architect, letter, hand, aimed, &mut orders));
    }
    for key in told {
        show_toast(&mut commands, tr(key), ToastKind::Error, load_font(&assets));
    }
    for order in orders {
        match (order.encode(), client.as_deref_mut()) {
            (Ok(msg), Some(client)) => {
                client.send_game_message(ClientToServerMessage::Feature(msg))
            }
            (Err(err), _) => error!("{err}"),
            (_, None) => {}
        }
    }
}

/// What a click does: starts a drawing on the block aimed at, finishes it with the button that
/// started it or drops it with the other, puts a paste or lays a stack. The lang key of what
/// keeps it from acting, if anything does.
fn click(
    architect: &mut Architect,
    button: MouseButton,
    alt: bool,
    target: Option<&RaycastResponse>,
    hand: Option<Material>,
    orders: &mut Vec<EditOrder>,
) -> Option<&'static str> {
    if let Some((drawing, finishing)) = architect.drawing.take() {
        if button != finishing {
            return None;
        }
        let area = drawing.area();
        match drawing.tool {
            Tool::Build => {
                let Some(material) = hand else {
                    return Some("world_edit.no_block");
                };
                orders.push(EditOrder::Fill {
                    area,
                    shape: architect.shape,
                    fill: architect.fill,
                    material,
                    mask: architect.mask,
                });
            }
            Tool::Carve => orders.push(clear(architect, area)),
            Tool::Select => {}
        }
        architect.selection = Some(area);
        return None;
    }
    match (architect.mode, button) {
        (Mode::Paste { turns }, MouseButton::Right) => {
            let area = *architect.ghosts.first()?;
            orders.push(EditOrder::Paste {
                at: area.min,
                turns,
                skip_air: architect.skip_air,
            });
            architect.selection = Some(area);
        }
        (Mode::Stack { count }, MouseButton::Right) => {
            let (Some(area), Some(last)) = (architect.selection, architect.ghosts.last()) else {
                return Some("world_edit.no_selection");
            };
            let step = (last.min - area.min).signum();
            orders.push(EditOrder::Stack { area, step, count });
            architect.mode = Mode::Draw;
        }
        (Mode::Paste { .. } | Mode::Stack { .. }, _) => architect.mode = Mode::Draw,
        (Mode::Draw, _) => {
            let target = target?;
            let tool = match button {
                _ if alt => Tool::Select,
                MouseButton::Right => Tool::Build,
                _ => Tool::Carve,
            };
            if tool == Tool::Build && hand.is_none() {
                return Some("world_edit.no_block");
            }
            let drawing = Drawing::start(tool, target.position, target.face.to_ivec3());
            architect.drawing = Some((drawing, button));
        }
    }
    None
}

/// The order that empties the cells of the shape in `area`.
fn clear(architect: &Architect, area: EditBox) -> EditOrder {
    EditOrder::Fill {
        area,
        shape: architect.shape,
        fill: Fill::Solid,
        material: Material::air(),
        mask: Mask::All,
    }
}

/// What Alt and `letter` do. The lang key of what keeps it from acting, if anything does.
fn letter_order(
    architect: &mut Architect,
    letter: char,
    hand: Option<Material>,
    aimed: Option<shared::world::BlockId>,
    orders: &mut Vec<EditOrder>,
) -> Option<&'static str> {
    let selection = architect.selection;
    let selected = || selection.ok_or("world_edit.no_selection");
    let outcome: Result<(), &'static str> = (|| {
        match letter {
            'z' => orders.push(EditOrder::Undo),
            'y' => orders.push(EditOrder::Redo),
            'f' => {
                let area = selected()?;
                let material = hand.ok_or("world_edit.no_block")?;
                orders.push(EditOrder::Fill {
                    area,
                    shape: architect.shape,
                    fill: architect.fill,
                    material,
                    mask: architect.mask,
                });
            }
            'd' => orders.push(clear(architect, selected()?)),
            'r' => {
                let area = selected()?;
                let replaced = aimed.ok_or("world_edit.no_aim")?;
                orders.push(EditOrder::Fill {
                    area,
                    shape: architect.shape,
                    fill: Fill::Solid,
                    material: hand.unwrap_or_else(Material::air),
                    mask: Mask::Only(replaced),
                });
            }
            'c' | 'x' => orders.push(EditOrder::Copy {
                area: selected()?,
                cut: letter == 'x',
            }),
            'v' => {
                architect.drawing = None;
                architect.mode = match architect.mode {
                    Mode::Paste { .. } => Mode::Draw,
                    _ if architect.clipboard.is_none() => {
                        return Err("world_edit.refused.empty_clipboard")
                    }
                    _ => Mode::Paste { turns: 0 },
                };
            }
            'e' => {
                selected()?;
                architect.drawing = None;
                architect.mode = match architect.mode {
                    Mode::Stack { .. } => Mode::Draw,
                    _ => Mode::Stack { count: 1 },
                };
            }
            's' => architect.shape = architect.shape.next(),
            'h' => architect.fill = architect.fill.next(),
            'm' => {
                architect.mask = match architect.mask {
                    Mask::All => Mask::Empty,
                    Mask::Empty => Mask::Blocks,
                    Mask::Blocks | Mask::Only(_) => Mask::All,
                }
            }
            'b' => architect.mix = !architect.mix,
            'a' => architect.skip_air = !architect.skip_air,
            'p' => architect.library = true,
            'q' => {
                architect.selection = None;
                architect.drawing = None;
                architect.mode = Mode::Draw;
            }
            _ => {}
        }
        Ok(())
    })();
    outcome.err()
}
