//! The Workshop of the official network (L'Atelier, `ServerToClientMessage::Workshop`): the
//! cosmetics of `rustcraft_protocol::cosmetics` by kind, trails, auras, feathers and titles, with
//! what each costs or how it is earned, those the player owns and those it wears. A cosmetic
//! chosen in the list is tried on the mannequin, a model in the player's skin that turns in its
//! picture, before it is bought; its button buys it for its shards, wears it or takes it off.
//! The shards and the Style level (one a cosmetic owned) are at the top.
//!
//! `/workshop` opens it, which the host of the Workshop in the lobby does too; the buttons run
//! `/workshop buy <id>`, `equip <id>` and `unequip <kind>`, and the server's answer shows the
//! Workshop again. Escape or Back close it.
//!
//! The keys, each shown where it acts: 1 to 9, 0, - and = try the cosmetics of the tab, Left and Right change
//! the tab, the key of `GameAction::ToggleReady` (G by default, the main button of the mini-games'
//! screens) presses the button of the cosmetic tried.

use std::collections::HashSet;
use std::f32::consts::TAU;
use std::sync::{Mutex, PoisonError};

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    camera::{visibility::RenderLayers, RenderTarget},
    input_focus::{tab_navigation::TabGroup, FocusCause, InputFocus},
    prelude::*,
    render::render_resource::TextureFormat,
    ui::Selected,
    ui_widgets::{observe, Activate},
};
use rand::Rng;
use rustcraft_protocol::cosmetics::{
    cosmetic_of, style_level, Cosmetic, CosmeticKind, Unlock, COSMETICS,
};
use shared::messages::WorkshopScreenView;
use shared::players::PLAYER_HEIGHT;

use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::player::cosmetics::{aura_motes, colour, trail_motes, MoteSpec, Motes};
use crate::player::model::{skin_material, spawn_player_model};
use crate::player::skin::{skin_texture, ChosenSkin};
use crate::state::{GameState, KeyMap};
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::chat::ChatOpensOver;
use crate::ui::hud::hotbar::{screen_key_index, screen_key_label};
use crate::ui::hud::round_intro::{EMBER, FROST, GOLD};
use crate::ui::hud::waiting_room::with_escape;
use crate::ui::hud::waiting_room::{with_key, WaitingRoomCommand};
use crate::ui::hud::{UIMode, UiDialog};
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::focus::{keep_focus_inside, release_focus};
use crate::ui::widgets::hints::{hint_bar, Hint, HINT_BAR_HEIGHT};
use crate::ui::widgets::list::{
    cards_of, spawn_list_card, spawn_scroll_list, CardSelected, WheelStep,
};
use crate::ui::widgets::tabs::{spawn_tabs, TabChange, Tabs, TabsOnArrows};
use crate::ui::widgets::{raised_bevel, sunken_bevel};

pub const WORKSHOP_TITLE: &str = "workshop.title";

const HINTS: [Hint; 4] = [
    Hint {
        keys: "1-9",
        action: "Try",
    },
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "←→",
        action: "Tabs",
    },
    Hint {
        keys: "Esc",
        action: "Back",
    },
];

const PANEL_WIDTH: f32 = 860.0;
const PANEL_HEIGHT: f32 = 620.0;
/// The width of the column of the mannequin, and the size of its picture.
const MANNEQUIN_WIDTH: f32 = 280.0;
const PICTURE: UVec2 = UVec2::new(280, 240);
/// The layer of the mannequin, its light, its motes and its camera: no other camera draws it.
pub const MANNEQUIN_LAYER: usize = 29;
/// How fast the mannequin turns, in radians a second, and how often its trail and its aura
/// leave a mote, in seconds.
const TURN_SPEED: f32 = 0.6;
const MOTE_PERIOD: f32 = 0.09;

/// The Workshop the server sent last, which opens the screen.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct Workshop(pub Option<WorkshopScreenView>);

/// The root of the screen.
#[derive(Component)]
pub struct WorkshopRoot;

/// What the screen shows: the kind of its tab, and the cosmetic tried on the mannequin.
#[derive(Component, Debug)]
struct WorkshopState {
    kind: CosmeticKind,
    tried: Option<&'static str>,
}

/// The parts of the screen filled again when the tab, the cosmetic tried or the Workshop change.
#[derive(Component)]
struct CosmeticList;
#[derive(Component)]
struct Details;
#[derive(Component)]
struct Header;

/// The button of the cosmetic tried, and the command it runs: what the main key presses.
#[derive(Component, Clone, Copy)]
struct TriedButton(WaitingRoomCommand);

/// A card of the list, and the cosmetic it shows.
#[derive(Component)]
struct CosmeticCard(&'static str);

/// The model of the mannequin, which turns; the scene of its picture; and the arrow it shows
/// when a feather is tried.
#[derive(Component)]
struct Mannequin;
#[derive(Component)]
struct MannequinScene;
#[derive(Component)]
struct MannequinArrow;

/// A request to close the screen, on its root, applied in `PostUpdate`.
#[derive(Component)]
struct CloseWorkshop;

pub fn workshop_plugin(app: &mut App) {
    app.init_resource::<Workshop>()
        .add_systems(
            Update,
            (
                workshop_keys,
                show_workshop.run_if(resource_changed::<Workshop>),
                // only while the Workshop shows its mannequin
                (turn_mannequin, dress_mannequin).run_if(any_with_component::<Mannequin>),
            )
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(PostUpdate, close_workshop);
}

/// Forgets the Workshop of an earlier session.
pub fn forget_workshop(mut workshop: ResMut<Workshop>) {
    workshop.0 = None;
}

/// The kind of each tab, and its label.
fn tab_label(kind: CosmeticKind) -> String {
    tr(&format!("workshop.kind.{}", kind.name())).to_string()
}

/// A command of the Workshop for the server, as a line of the chat. The lines are few (a buy and
/// a wear of each cosmetic, a take-off of each kind), each made once.
fn command(line: String) -> WaitingRoomCommand {
    static LINES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut lines = LINES.lock().unwrap_or_else(PoisonError::into_inner);
    let lines = lines.get_or_insert_with(HashSet::new);
    let line = match lines.get(line.as_str()) {
        Some(&known) => known,
        None => {
            let made: &'static str = Box::leak(line.into_boxed_str());
            lines.insert(made);
            made
        }
    };
    WaitingRoomCommand(line)
}

/// What a cosmetic is for `view`: owned, worn, and the line of its state.
fn state_line(cosmetic: &Cosmetic, view: &WorkshopScreenView) -> (bool, bool, String) {
    let owned = view.owned.iter().any(|id| id == cosmetic.id);
    let worn = looks_of(view, cosmetic.kind) == Some(cosmetic.id);
    let line = if worn {
        tr("workshop.worn").to_string()
    } else if owned {
        tr("workshop.owned").to_string()
    } else {
        unlock_line(cosmetic)
    };
    (owned, worn, line)
}

/// How a cosmetic not owned is had: its price, or what earns it.
pub fn unlock_line(cosmetic: &Cosmetic) -> String {
    match cosmetic.unlock {
        Unlock::Shards(price) => trf("workshop.price", &[("price", &price)]),
        Unlock::Level(level) => trf("workshop.unlock.level", &[("level", &level)]),
        Unlock::Trophy(trophy) => trf(
            "workshop.unlock.trophy",
            &[("trophy", &tr(&format!("trophy.{trophy}")))],
        ),
        Unlock::Season { season, tier } => trf(
            "workshop.unlock.season",
            &[("season", &season), ("tier", &tier)],
        ),
    }
}

fn looks_of(view: &WorkshopScreenView, kind: CosmeticKind) -> Option<&str> {
    match kind {
        CosmeticKind::Trail => view.looks.trail.as_deref(),
        CosmeticKind::Aura => view.looks.aura.as_deref(),
        CosmeticKind::Feather => view.looks.feather.as_deref(),
        CosmeticKind::Title => view.looks.title.as_deref(),
    }
}

/// Escape closes the screen; the keys 1 to 9, 0, - and = try the cosmetic of their rank in the tab, and the
/// main key presses the button of the one tried. Not while a text field has the keys.
#[allow(clippy::too_many_arguments)]
fn workshop_keys(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Option<Res<UIMode>>,
    roots: Query<Entity, With<WorkshopRoot>>,
    lists: Query<Entity, With<CosmeticList>>,
    children: Query<&Children>,
    tried: Query<&TriedButton>,
    mut focus: ResMut<InputFocus>,
    mut sent: MessageWriter<WaitingRoomCommand>,
    mut commands: Commands,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    if ui_mode.is_some_and(|mode| *mode == UIMode::Typing) {
        return;
    }
    if is_action_just_pressed(GameAction::Escape, &keys, &key_map) {
        commands.entity(root).insert(CloseWorkshop);
        return;
    }
    if let Some(index) = screen_key_index(&keys) {
        // the focus on a card selects it, and tries it (`try_selected`)
        let card = lists
            .iter()
            .find_map(|list| cards_of(list, &children).get(index).copied());
        if let Some(card) = card {
            focus.set(card, FocusCause::Navigated);
        }
    }
    if is_action_just_pressed(GameAction::ToggleReady, &keys, &key_map) {
        for button in &tried {
            sent.write(button.0);
        }
    }
}

/// Opens the screen when a Workshop comes, or shows the new one.
#[allow(clippy::too_many_arguments)]
fn show_workshop(
    workshop: Res<Workshop>,
    states: Query<&WorkshopState>,
    lists: Query<Entity, With<CosmeticList>>,
    details: Query<Entity, With<Details>>,
    headers: Query<Entity, With<Header>>,
    assets: Res<AssetServer>,
    key_map: Res<KeyMap>,
    chosen: Res<ChosenSkin>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    let Some(view) = &workshop.0 else {
        return;
    };
    let font: Handle<Font> = assets.load(FONT_PATH);
    let Ok(state) = states.single() else {
        let texture = skin_texture(&chosen.skin, &assets, &mut images);
        let material = materials.add(skin_material(texture));
        let picture = images.add(Image::new_target_texture(
            PICTURE.x,
            PICTURE.y,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
        spawn_mannequin_scene(&mut commands, &mut meshes, material, picture.clone());
        spawn_workshop(&mut commands, &assets, picture, view);
        return;
    };
    for header in &headers {
        fill_header(&mut commands, header, view, &font);
    }
    for list in &lists {
        fill_list(&mut commands, list, state, view, &font);
    }
    for panel in &details {
        fill_details(&mut commands, panel, state, view, &key_map, &font);
    }
}

/// The screen of `view`, on the tab of the trails, its mannequin's picture being `picture`.
fn spawn_workshop(
    commands: &mut Commands,
    assets: &AssetServer,
    picture: Handle<Image>,
    view: &WorkshopScreenView,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            WorkshopRoot,
            ChatOpensOver,
            WorkshopState {
                kind: CosmeticKind::Trail,
                tried: None,
            },
            UiDialog,
            Visibility::Visible,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(tr(WORKSHOP_TITLE)),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect {
                    top: px(theme::space_xl()),
                    bottom: px(HINT_BAR_HEIGHT + theme::space_xl()),
                    left: px(theme::space_l()),
                    right: px(theme::space_l()),
                },
                ..default()
            },
            BackgroundColor(theme::bevel_lo().with_alpha(0.7)),
            GlobalZIndex(6),
            TabGroup::modal(),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    let panel = commands
        .spawn((
            Node {
                width: px(PANEL_WIDTH),
                max_width: percent(100),
                height: px(PANEL_HEIGHT),
                max_height: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                padding: UiRect::all(px(theme::space_l())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::panel()),
            raised_bevel(),
            ChildOf(root),
        ))
        .id();
    let header = commands
        .spawn((
            Header,
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Baseline,
                column_gap: px(theme::space_l()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    fill_header(commands, header, view, &font);
    let labels = CosmeticKind::ALL.map(tab_label);
    let labels = labels.each_ref().map(String::as_str);
    let tabs = Tabs {
        label: tr(WORKSHOP_TITLE),
        tabs: &labels,
        selected: 0,
    };
    let bar = spawn_tabs(commands, &tabs, font.clone());
    commands
        .entity(bar)
        .insert((ChildOf(panel), TabsOnArrows))
        .observe(choose_tab);
    let body = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::space_l()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let left = commands
        .spawn((
            Node {
                width: px(MANNEQUIN_WIDTH),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(body),
        ))
        .id();
    commands.spawn((
        ImageNode::new(picture),
        Node {
            width: px(PICTURE.x as f32),
            height: px(PICTURE.y as f32),
            border: UiRect::all(px(theme::bevel_width())),
            ..default()
        },
        BackgroundColor(theme::slot()),
        sunken_bevel(),
        ChildOf(left),
    ));
    commands.spawn((
        Details,
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_xs()),
            ..default()
        },
        ChildOf(left),
    ));
    let parts = spawn_scroll_list(commands, WheelStep::Item);
    commands.entity(parts.frame).insert(ChildOf(body));
    commands
        .entity(parts.list)
        .insert((
            CosmeticList,
            AccessibilityNode(accesskit::Node::new(Role::List)),
            AccessibleLabel::new(tr(WORKSHOP_TITLE)),
        ))
        .observe(try_selected);
    commands.spawn((
        Node::default(),
        ChildOf(panel),
        children![(
            button(
                &with_escape(tr("common.back")),
                ButtonVariant::Default,
                font.clone()
            ),
            observe(move |_: On<Activate>, mut commands: Commands| {
                commands.entity(root).insert(CloseWorkshop);
            }),
        )],
    ));
    commands.spawn((
        hint_bar(&HINTS, font, assets.load(MONO_FONT_PATH)),
        ChildOf(root),
    ));
    keep_focus_inside(commands, root, Some(bar));
    commands.trigger(TabChange {
        entity: bar,
        index: 0,
    });
}

fn text(content: impl Into<String>, size: f32, color: Color, font: &Handle<Font>) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            font: font.clone().into(),
            font_size: px(size).into(),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// The title, the shards and the Style level.
fn fill_header(
    commands: &mut Commands,
    header: Entity,
    view: &WorkshopScreenView,
    font: &Handle<Font>,
) {
    commands.entity(header).despawn_related::<Children>();
    let style = style_level(view.owned.len());
    commands.spawn((
        text(tr(WORKSHOP_TITLE), theme::font_xl(), EMBER, font),
        ChildOf(header),
    ));
    commands.spawn((
        Node {
            column_gap: px(theme::space_l()),
            align_items: AlignItems::Baseline,
            ..default()
        },
        ChildOf(header),
        children![
            text(
                trf("workshop.shards", &[("shards", &view.shards)]),
                theme::font_l(),
                GOLD,
                font
            ),
            text(
                trf(
                    "workshop.style",
                    &[
                        ("level", &style),
                        ("owned", &view.owned.len()),
                        ("total", &COSMETICS.len())
                    ]
                ),
                theme::font_m(),
                FROST,
                font
            ),
        ],
    ));
}

/// The cards of the cosmetics of the tab, the one tried selected.
fn fill_list(
    commands: &mut Commands,
    list: Entity,
    state: &WorkshopState,
    view: &WorkshopScreenView,
    font: &Handle<Font>,
) {
    commands.entity(list).despawn_related::<Children>();
    for (index, cosmetic) in COSMETICS
        .iter()
        .filter(|c| c.kind == state.kind)
        .enumerate()
    {
        let name = tr(&format!("cosmetic.{}", cosmetic.id)).to_string();
        let (owned, worn, line) = state_line(cosmetic, view);
        let card = spawn_list_card(commands, list, &name);
        commands
            .entity(card)
            .insert(CosmeticCard(cosmetic.id))
            .entry::<Node>()
            .and_modify(|mut node| {
                node.justify_content = JustifyContent::SpaceBetween;
            });
        if state.tried == Some(cosmetic.id) {
            commands.entity(card).insert(Selected);
        }
        let [main, light] = cosmetic.colours.map(colour);
        // its key, as on the cards of a shop
        let key = screen_key_label(index);
        let swatch = |tint: Color| {
            (
                Node {
                    width: px(12),
                    height: px(12),
                    ..default()
                },
                BackgroundColor(tint),
                Pickable::IGNORE,
            )
        };
        commands.spawn((
            Node {
                column_gap: px(theme::space_s()),
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(card),
            children![
                text(key, theme::font_s(), GOLD, font),
                swatch(main),
                swatch(light),
                text(name, theme::font_m(), theme::text(), font),
            ],
        ));
        let tint = if worn {
            GOLD
        } else if owned {
            theme::ok()
        } else {
            theme::muted()
        };
        commands.spawn((text(line, theme::font_s(), tint, font), ChildOf(card)));
    }
}

/// The name, the description and the state of the cosmetic tried, and the button that buys,
/// wears or takes it off.
fn fill_details(
    commands: &mut Commands,
    panel: Entity,
    state: &WorkshopState,
    view: &WorkshopScreenView,
    key_map: &KeyMap,
    font: &Handle<Font>,
) {
    commands.entity(panel).despawn_related::<Children>();
    let Some(cosmetic) = state.tried.and_then(cosmetic_of) else {
        commands.spawn((
            text(tr("workshop.try"), theme::font_s(), theme::muted(), font),
            ChildOf(panel),
        ));
        return;
    };
    let (owned, worn, line) = state_line(cosmetic, view);
    commands.spawn((
        text(
            tr(&format!("cosmetic.{}", cosmetic.id)),
            theme::font_l(),
            colour(cosmetic.colours[0]),
            font,
        ),
        ChildOf(panel),
    ));
    commands.spawn((
        text(
            tr(&format!("cosmetic.{}.desc", cosmetic.id)),
            theme::font_s(),
            theme::muted(),
            font,
        ),
        ChildOf(panel),
    ));
    // the price of one to buy is on its button
    if owned || !matches!(cosmetic.unlock, Unlock::Shards(_)) {
        commands.spawn((
            text(line, theme::font_s(), theme::text(), font),
            ChildOf(panel),
        ));
    }
    let (label, sent, variant) = if worn {
        (
            tr("workshop.unequip").to_string(),
            command(format!("workshop unequip {}", cosmetic.kind.name())),
            ButtonVariant::Default,
        )
    } else if owned {
        (
            tr("workshop.equip").to_string(),
            command(format!("workshop equip {}", cosmetic.id)),
            ButtonVariant::Primary,
        )
    } else if let Unlock::Shards(price) = cosmetic.unlock {
        (
            trf("workshop.buy", &[("price", &price)]),
            command(format!("workshop buy {}", cosmetic.id)),
            ButtonVariant::Primary,
        )
    } else {
        return;
    };
    commands.spawn((
        Node::default(),
        ChildOf(panel),
        children![(
            button(
                &with_key(&label, GameAction::ToggleReady, key_map),
                variant,
                font.clone()
            ),
            TriedButton(sent),
            observe(
                move |_: On<Activate>, mut sent_commands: MessageWriter<WaitingRoomCommand>| {
                    sent_commands.write(sent);
                }
            ),
        )],
    ));
    if let Some(refused) = &view.refused {
        commands.spawn((
            text(tr(refused), theme::font_s(), theme::danger(), font),
            ChildOf(panel),
        ));
    }
}

/// Shows the tab chosen, nothing tried.
fn choose_tab(
    change: On<TabChange>,
    mut states: Query<&mut WorkshopState>,
    lists: Query<Entity, With<CosmeticList>>,
    details: Query<Entity, With<Details>>,
    workshop: Res<Workshop>,
    assets: Res<AssetServer>,
    key_map: Res<KeyMap>,
    mut commands: Commands,
) {
    let (Ok(mut state), Some(view)) = (states.single_mut(), &workshop.0) else {
        return;
    };
    state.kind = CosmeticKind::ALL[change.index];
    state.tried = None;
    let font: Handle<Font> = assets.load(FONT_PATH);
    for list in &lists {
        fill_list(&mut commands, list, &state, view, &font);
    }
    for panel in &details {
        fill_details(&mut commands, panel, &state, view, &key_map, &font);
    }
}

/// Tries the cosmetic of the card selected on the mannequin.
fn try_selected(
    selected: On<CardSelected>,
    cards: Query<&CosmeticCard>,
    mut states: Query<&mut WorkshopState>,
    details: Query<Entity, With<Details>>,
    workshop: Res<Workshop>,
    assets: Res<AssetServer>,
    key_map: Res<KeyMap>,
    mut commands: Commands,
) {
    let (Ok(card), Ok(mut state), Some(view)) =
        (cards.get(selected.card), states.single_mut(), &workshop.0)
    else {
        return;
    };
    state.tried = Some(card.0);
    let font: Handle<Font> = assets.load(FONT_PATH);
    for panel in &details {
        fill_details(&mut commands, panel, &state, view, &key_map, &font);
    }
}

/// The mannequin in `material`, its light and the camera that draws them into `picture`, on
/// `MANNEQUIN_LAYER`.
fn spawn_mannequin_scene(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    picture: Handle<Image>,
) {
    let layers = RenderLayers::layer(MANNEQUIN_LAYER);
    let middle = Vec3::Y * PLAYER_HEIGHT / 2.0;
    commands.spawn((
        MannequinScene,
        Camera3d::default(),
        Camera {
            order: -1,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        RenderTarget::Image(picture.into()),
        Transform::from_xyz(0.0, middle.y + 0.5, -3.6).looking_at(middle + Vec3::Y * 0.1, Vec3::Y),
        layers.clone(),
        DespawnOnExit(GameState::Game),
    ));
    commands.spawn((
        MannequinScene,
        DirectionalLight {
            illuminance: 7000.0,
            ..default()
        },
        Transform::from_xyz(1.0, 2.0, -2.0).looking_at(Vec3::ZERO, Vec3::Y),
        layers.clone(),
        DespawnOnExit(GameState::Game),
    ));
    commands
        .spawn((
            MannequinScene,
            Mannequin,
            Transform::from_translation(middle),
            Visibility::default(),
            layers.clone(),
            DespawnOnExit(GameState::Game),
        ))
        .with_children(|body| {
            spawn_player_model(body, meshes, material, PLAYER_HEIGHT, layers);
        });
}

/// Turns the mannequin about its height.
fn turn_mannequin(time: Res<Time>, mut models: Query<&mut Transform, With<Mannequin>>) {
    for mut transform in &mut models {
        transform.rotate_y(TURN_SPEED * time.delta_secs());
    }
}

/// An arrow of a few cubes, its feathers in `rgb`, beside the mannequin.
fn spawn_arrow(commands: &mut Commands, motes: &mut Motes, rgb: u32, layers: &RenderLayers) {
    let parts = [
        (0x8A5F34, Vec3::ZERO, Vec3::new(0.05, 0.05, 0.8)),
        (
            0x79828C,
            Vec3::new(0.0, 0.0, 0.43),
            Vec3::new(0.09, 0.09, 0.1),
        ),
        (rgb, Vec3::new(0.0, 0.0, -0.32), Vec3::new(0.02, 0.18, 0.2)),
        (rgb, Vec3::new(0.0, 0.0, -0.32), Vec3::new(0.18, 0.02, 0.2)),
    ];
    let arrow = commands
        .spawn((
            MannequinScene,
            MannequinArrow,
            Transform::from_xyz(-0.75, 1.0, 0.0)
                .with_rotation(Quat::from_rotation_x(-0.6) * Quat::from_rotation_y(0.4)),
            Visibility::default(),
            layers.clone(),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    for (part_rgb, at, size) in parts {
        let (mesh, material) = motes.cube(part_rgb);
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_translation(at).with_scale(size),
            layers.clone(),
            ChildOf(arrow),
        ));
    }
}

/// Dresses the mannequin in the cosmetic tried: its trail streams from its feet as if it ran,
/// its aura rises around it, its feathers are on an arrow beside it.
fn dress_mannequin(
    time: Res<Time>,
    states: Query<&WorkshopState, Changed<WorkshopState>>,
    all_states: Query<&WorkshopState>,
    arrows: Query<Entity, With<MannequinArrow>>,
    models: Query<&Transform, With<Mannequin>>,
    mut wait: Local<f32>,
    mut motes: Motes,
    mut commands: Commands,
) {
    let layers = RenderLayers::layer(MANNEQUIN_LAYER);
    if let Ok(state) = states.single() {
        for arrow in &arrows {
            commands.entity(arrow).despawn();
        }
        if let Some(feather) = state.tried.and_then(cosmetic_of) {
            if feather.kind == CosmeticKind::Feather {
                spawn_arrow(&mut commands, &mut motes, feather.colours[0], &layers);
            }
        }
    }
    let (Ok(state), Ok(model)) = (all_states.single(), models.single()) else {
        return;
    };
    let Some(cosmetic) = state.tried.and_then(cosmetic_of) else {
        return;
    };
    *wait -= time.delta_secs();
    if *wait > 0.0 {
        return;
    }
    *wait = MOTE_PERIOD;
    let mut rng = rand::thread_rng();
    let feet = Vec3::ZERO;
    let specs: Vec<MoteSpec> = match cosmetic.kind {
        CosmeticKind::Trail => {
            // the model faces -Z: its back is +Z, where the trail streams off
            let back = model.rotation * Vec3::Z;
            trail_motes(cosmetic, feet + back * 0.3, &mut rng)
                .into_iter()
                .map(|spec| MoteSpec {
                    velocity: spec.velocity + back * rng.gen_range(1.0..1.6),
                    ..spec
                })
                .collect()
        }
        CosmeticKind::Aura => {
            // now and then, a flare, as on a win
            let flares = rng.gen_range(0.0..TAU) < 0.05;
            aura_motes(cosmetic, feet, flares, &mut rng)
        }
        _ => Vec::new(),
    };
    for spec in specs {
        motes.spawn(&mut commands, spec, Some(&layers));
    }
}

/// Closes the screen, its mannequin with it.
fn close_workshop(
    roots: Query<Entity, (With<WorkshopRoot>, With<CloseWorkshop>)>,
    scenes: Query<Entity, With<MannequinScene>>,
    mut workshop: ResMut<Workshop>,
    mut focus: ResMut<InputFocus>,
    parents: Query<&ChildOf>,
    mut commands: Commands,
) {
    for root in &roots {
        commands.entity(root).despawn();
        for scene in &scenes {
            commands.entity(scene).despawn();
        }
        workshop.0 = None;
        release_focus(root, &mut focus, &parents);
    }
}

#[cfg(test)]
mod tests {
    use shared::messages::LooksView;

    use super::*;

    pub(crate) fn workshop() -> WorkshopScreenView {
        WorkshopScreenView {
            shards: 245,
            owned: vec![
                "trail_frost".into(),
                "trail_ash".into(),
                "title_spark".into(),
            ],
            looks: LooksView {
                trail: Some("trail_frost".into()),
                title: Some("title_spark".into()),
                ..default()
            },
            refused: None,
        }
    }

    #[test]
    fn a_cosmetic_shows_its_price_what_earns_it_or_that_it_is_owned_or_worn() {
        crate::i18n::in_language(crate::i18n::Language::English, || {
            let view = workshop();
            let line = |id| state_line(cosmetic_of(id).unwrap(), &view);
            assert_eq!(line("trail_frost"), (true, true, "Worn".to_string()));
            assert_eq!(line("trail_ash"), (true, false, "Owned".to_string()));
            assert_eq!(line("trail_embers").2, "150 shards");
            assert_eq!(line("title_legend").2, "Earned at level 25");
            assert_eq!(line("aura_crowned").2, "Earned with the trophy Crowned");
            assert_eq!(
                command("workshop buy x".into()),
                command("workshop buy x".into())
            );
        });
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_workshop() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden.world_mut().init_resource::<InputFocus>();
        golden
            .world_mut()
            .insert_resource(Workshop(Some(workshop())));
        golden
            .world_mut()
            .insert_resource(crate::input::keyboard::default_bindings());
        golden
            .world_mut()
            .commands()
            .queue(move |world: &mut World| {
                let assets = world.resource::<AssetServer>().clone();
                let picture = world
                    .resource_mut::<Assets<Image>>()
                    .add(Image::transparent());
                let view = world.resource::<Workshop>().0.clone().unwrap();
                spawn_workshop(&mut world.commands(), &assets, picture, &view);
                world.flush();
                let font: Handle<Font> = assets.load(FONT_PATH);
                let state = WorkshopState {
                    kind: CosmeticKind::Trail,
                    tried: Some("trail_embers"),
                };
                let mut query = world.query_filtered::<Entity, With<CosmeticList>>();
                let list = query.single(world).unwrap();
                let mut query = world.query_filtered::<Entity, With<Details>>();
                let details = query.single(world).unwrap();
                let mut commands = world.commands();
                fill_list(&mut commands, list, &state, &view, &font);
                fill_details(
                    &mut commands,
                    details,
                    &state,
                    &view,
                    &crate::input::keyboard::default_bindings(),
                    &font,
                );
                world.flush();
            });
        golden.world_mut().flush();
        golden.world_mut().resource_mut::<InputFocus>().clear();
        golden.wait_for_fonts();
        golden.frames(1);
        golden.assert_matches("workshop");
    }
}
