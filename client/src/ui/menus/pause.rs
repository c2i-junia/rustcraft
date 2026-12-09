//! The pause menu, over the game, which goes on beneath it: back to the game, the settings,
//! saving, and leaving. Escape opens it during gameplay and closes it.

use crate::i18n::{tr, trf};
use std::time::{Duration, Instant};

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    camera::visibility::VisibilitySystems,
    clipboard::Clipboard,
    ecs::system::SystemParam,
    input_focus::{
        tab_navigation::{TabGroup, TabIndex},
        AutoFocus, InputFocus, InputFocusVisible,
    },
    prelude::*,
    ui::InteractionDisabled,
    ui_widgets::{observe, Activate},
};
use bevy_renet::RenetClient;
use shared::messages::WaitingRoomView;
use shared::world::WorldRules;
use shared::{ActiveFeatures, GameFolderPaths, SaveCounter};

use crate::account::Account;
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::friends::{close_to_friends, open_to_friends, FriendsHosting};
use crate::network::leave::{leaving, LeaveGame, Leaving};
use crate::network::save::send_save_request_to_server;
use crate::network::session::{end_session, SessionOrigin};
use crate::network::{LocalSaves, LocalServerAddress, LocalSoloHost};
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::{load_font, FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::chat::fade_chat_messages_system;
use crate::ui::hud::codex::{CodexRoot, OpenCodex};
use crate::ui::hud::item_browser::browser_takes_escape;
use crate::ui::hud::minimap::world_map::WorldMapRoot;
use crate::ui::hud::minimap::MinimapRoot;
use crate::ui::hud::reticle::show_reticle;
use crate::ui::hud::waiting_room::{WaitingRoom, LOBBY_COMMAND, READY_COMMAND};
use crate::ui::hud::{HudBottom, InventoryRoot, UIMode, UiDialog};
use crate::ui::menus::death::DeathScreen;
use crate::ui::menus::modal_open;
use crate::ui::menus::packs::catalog::Catalog;
use crate::ui::menus::progress::{OpenProgress, ProgressRoot};
use crate::ui::menus::rules::{spawn_rules_panel, RulesEditorSpec, RulesPanel};
use crate::ui::menus::settings::controls::KeyCapture;
use crate::ui::menus::settings::{close_settings, spawn_settings, SettingsContext, SettingsRoot};
use crate::ui::quit::QuittingCard;
use crate::ui::theme;
use crate::ui::widgets::button::{button, set_label, ButtonVariant};
use crate::ui::widgets::focus::{keep_focus_inside, ArrowNav};
use crate::ui::widgets::hints::{hint_bar, Hint, HintBar, HINT_BAR_HEIGHT};
use crate::ui::widgets::text_field::{text_field_focused, TextFieldSystems};
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// The title of the pause menu. Not "Paused": the server keeps ticking beneath it.
pub const PAUSE_TITLE: &str = "pause.title";

/// The key hints of the pause menu.
pub const PAUSE_HINTS: [Hint; 3] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "Enter",
        action: "Select",
    },
    Hint {
        keys: "Esc",
        action: "Back",
    },
];

/// The label of "Save now", and of "Save and quit to title", while the world is being saved.
pub const SAVING: &str = "pause.saving";

/// The toast once the world is saved.
pub const WORLD_SAVED: &str = "pause.saved";

/// The toast when the world was not saved, or not in time.
pub const SAVE_FAILED: &str = "pause.save_failed";

/// How long "Save now" waits for the world to be written before saying it could not be saved.
pub const SAVE_TIMEOUT: Duration = Duration::from_secs(10);

/// The width of the panel of the pause menu.
const PANEL_WIDTH: f32 = 320.0;

/// The root of the pause menu, spawned when it opens and despawned when it closes.
#[derive(Component)]
pub struct PauseMenu;

/// A request to close the pause menu, on its root, applied in `PostUpdate`: the key or the click
/// that asked for it must not also act on the game.
#[derive(Component)]
struct ClosePause;

/// The buttons of the pause menu.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PauseButton {
    BackToGame,
    /// Says the player is ready in the waiting room of a mini-game, or no longer (`/start`).
    Ready,
    /// Goes back to the lobby of the official network from a waiting room (`/lobby`).
    BackToLobby,
    Progress,
    Codex,
    Settings,
    /// Opens the rules of the world over the pause menu (`ui/menus/rules.rs`).
    Rules,
    /// Opens the friends of the account over the game (`ui/menus/friends.rs`).
    FriendsList,
    /// Opens the world to friends through the hub's relay, or closes it (`network::friends`).
    Friends,
    /// Copies the code of the world open to friends; shown while it is.
    CopyCode,
    /// Writes the performance report, while it records (`perf_report`).
    PerfReport,
    SaveNow,
    SaveAndQuit,
    Disconnect,
    /// Opens the game of the bench again, on a new world (`crate::bench`).
    BenchRestart,
    /// Goes back to the menu of the bench.
    BenchLeave,
}

impl PauseButton {
    pub fn label(self) -> &'static str {
        match self {
            PauseButton::BackToGame => tr("pause.back"),
            PauseButton::Ready => tr("waiting_room.ready"),
            PauseButton::BackToLobby => tr("waiting_room.lobby"),
            PauseButton::Progress => tr("progress.title"),
            PauseButton::Codex => tr("codex.title"),
            PauseButton::Settings => tr("settings.title"),
            PauseButton::Rules => tr("pause.rules"),
            PauseButton::FriendsList => tr("pause.friends"),
            PauseButton::Friends => tr("friends.open"),
            PauseButton::CopyCode => tr("friends.copy"),
            PauseButton::PerfReport => tr("pause.perf_report"),
            PauseButton::SaveNow => tr("pause.save_now"),
            PauseButton::SaveAndQuit => tr("pause.save_quit"),
            PauseButton::Disconnect => tr("pause.disconnect"),
            PauseButton::BenchRestart => tr("bench.restart"),
            PauseButton::BenchLeave => tr("bench.leave"),
        }
    }

    /// Whether the button leaves the game: it sits apart from the others.
    pub fn leaves(self) -> bool {
        matches!(
            self,
            PauseButton::SaveAndQuit | PauseButton::Disconnect | PauseButton::BenchLeave
        )
    }
}

/// A save asked by "Save now": the counts of saves written and failed when it was asked, and
/// when.
#[derive(Resource)]
pub struct SaveNow {
    pub from: u64,
    pub failures: u64,
    pub since: Instant,
}

/// The saves of the world played last, watched for a failing autosave: the counts last seen,
/// and whether a failure was told since the last save written.
#[derive(Resource)]
struct AutosaveWatch {
    saves: SaveCounter,
    saved: u64,
    failed: u64,
    told: bool,
}

/// `Some(true)` once the counter passed `from`, `Some(false)` once a save `failed` since, or
/// after SAVE_TIMEOUT, else `None`.
pub fn save_outcome(from: u64, now: u64, failed: bool, elapsed: Duration) -> Option<bool> {
    if now > from {
        Some(true)
    } else if failed || elapsed >= SAVE_TIMEOUT {
        Some(false)
    } else {
        None
    }
}

/// The buttons of the pause menu, top to bottom: a world's, or a server's (Decision 2). A
/// server is not the player's to save, and ignores a client's save request.
pub fn pause_buttons(origin: Option<&SessionOrigin>) -> &'static [PauseButton] {
    match origin {
        Some(SessionOrigin::Server { .. }) => &[
            PauseButton::BackToGame,
            PauseButton::Progress,
            PauseButton::Codex,
            PauseButton::Settings,
            PauseButton::Rules,
            PauseButton::FriendsList,
            PauseButton::Disconnect,
        ],
        Some(SessionOrigin::World { .. }) | None => &[
            PauseButton::BackToGame,
            PauseButton::Progress,
            PauseButton::Codex,
            PauseButton::Settings,
            PauseButton::Rules,
            PauseButton::FriendsList,
            PauseButton::Friends,
            PauseButton::SaveNow,
            PauseButton::SaveAndQuit,
        ],
    }
}

/// The buttons of the pause menu of a game of the bench (`crate::bench`): nothing to save, a
/// new world at will.
pub const BENCH_PAUSE_BUTTONS: [PauseButton; 5] = [
    PauseButton::BackToGame,
    PauseButton::BenchRestart,
    PauseButton::Codex,
    PauseButton::Settings,
    PauseButton::BenchLeave,
];

pub fn pause_plugin(app: &mut App) {
    app.add_systems(
        Update,
        toggle_pause_menu
            .after(GameSet::UiMode)
            .run_if(in_state(GameState::Game))
            .run_if(not(modal_open))
            .run_if(not(text_field_focused))
            // the view of the item browser, then its open drawer, close first
            .run_if(not(browser_takes_escape))
            .run_if(not(leaving)),
    )
    // after the menu opens: a menu opened while saving never shows "Save now" enabled; never
    // while leaving, whose buttons stay disabled
    .add_systems(
        Update,
        watch_save_now
            .after(toggle_pause_menu)
            .run_if(in_state(GameState::Game))
            .run_if(resource_exists::<SaveNow>)
            .run_if(not(leaving)),
    )
    .add_systems(Update, show_leaving.run_if(leaving))
    .add_systems(
        Update,
        show_friends_hosting.run_if(resource_exists::<FriendsHosting>),
    )
    .add_systems(
        Update,
        label_ready_button
            .run_if(resource_exists_and_changed::<WaitingRoom>)
            .run_if(not(leaving)),
    )
    // a failure "Save now" waits for is its to tell; the last save of a world left, or of its
    // server finishing in the background, is still told in the menus
    .add_systems(
        Update,
        watch_autosaves
            .before(watch_save_now)
            .run_if(resource_exists::<AutosaveWatch>),
    )
    .add_systems(OnEnter(GameState::Game), watch_the_saves_of_the_world)
    .add_systems(OnExit(GameState::Game), |mut commands: Commands| {
        commands.remove_resource::<SaveNow>();
    })
    // the HUD hides in the frame the menus first show, and shows again in the frame they are
    // gone; the chat lines over the game too, also in the frame the chat closes
    .add_systems(
        PostUpdate,
        (
            close_pause_menu,
            (
                hide_hud_under_menus,
                show_reticle,
                fade_chat_messages_system.after(TextFieldSystems),
            )
                .after(close_pause_menu)
                .after(close_settings)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(GameState::Game)),
        ),
    );
}

/// The overlays the game's HUD hides under: the pause menu, the in-game settings, the progress, the card
/// shown while quitting, the world map, the death screen, the results of a round, the profile and the Workshop. An overlay over the game joins them here, so that the hotbar, the
/// reticle and the chat lines all hide under it.
pub type Overlays<'w, 's> = Query<
    'w,
    's,
    (),
    Or<(
        With<PauseMenu>,
        With<SettingsRoot>,
        With<ProgressRoot>,
        With<CodexRoot>,
        With<QuittingCard>,
        With<WorldMapRoot>,
        With<DeathScreen>,
        With<crate::ui::menus::round_results::RoundResultsRoot>,
        With<crate::ui::menus::profile::ProfileRoot>,
        With<crate::ui::menus::workshop::WorkshopRoot>,
        With<crate::ui::menus::friends::FriendsRoot>,
        With<RulesPanel>,
    )>,
>;

/// Whether an overlay is open over the game.
pub fn overlay_open(overlays: Overlays) -> bool {
    !overlays.is_empty()
}

/// Escape opens the pause menu during gameplay, closes the inventory, or asks the pause menu to
/// close. The settings over the pause menu, and a key slot waiting for a key, take Escape for
/// themselves.
#[allow(clippy::too_many_arguments)]
pub(crate) fn toggle_pause_menu(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    capture: Res<KeyCapture>,
    menus: Query<Entity, With<PauseMenu>>,
    settings: Query<
        (),
        Or<(
            With<SettingsRoot>,
            With<ProgressRoot>,
            With<CodexRoot>,
            With<crate::ui::menus::profile::ProfileRoot>,
            With<crate::ui::menus::workshop::WorkshopRoot>,
            With<crate::ui::menus::friends::FriendsRoot>,
            With<RulesPanel>,
        )>,
    >,
    mut inventory: Query<&mut Visibility, With<InventoryRoot>>,
    origin: Option<Res<SessionOrigin>>,
    bench: Option<Res<crate::bench::BenchSession>>,
    (recorder, graphics): (
        Option<Res<crate::perf_report::recorder::Recorder>>,
        Option<Res<crate::world::GraphicsSettings>>,
    ),
    room: Option<Res<WaitingRoom>>,
    assets: Res<AssetServer>,
    mut focus_visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    if !is_action_just_pressed(GameAction::Escape, &keys, &key_map) {
        return;
    }
    if !settings.is_empty() || capture.is_active() {
        return;
    }
    if let Ok(menu) = menus.single() {
        commands.entity(menu).insert(ClosePause);
    } else if *ui_mode == UIMode::Closed {
        spawn_pause_menu(
            &mut commands,
            &assets,
            (origin.as_deref(), bench.is_some()),
            recorder.is_some() && graphics.is_some_and(|g| crate::perf_report::reports(&g)),
            room.as_ref().and_then(|room| room.0.as_ref()),
        );
        // opened from the keyboard: the ring shows where Enter goes
        focus_visible.0 = true;
    } else if let Ok(mut inventory) = inventory.single_mut() {
        // the chat closes itself
        *inventory = Visibility::Hidden;
    }
}

/// Spawns the pause menu of the session started from `origin`, the focus on Back to game. In the
/// waiting room `room` of a mini-game, Ready and Back to lobby follow Back to game.
pub(crate) fn spawn_pause_menu(
    commands: &mut Commands,
    assets: &AssetServer,
    (origin, bench): (Option<&SessionOrigin>, bool),
    recording: bool,
    room: Option<&WaitingRoomView>,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            PauseMenu,
            UiDialog,
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(tr(PAUSE_TITLE)),
            TabGroup::modal(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::bottom(px(HINT_BAR_HEIGHT)),
                ..default()
            },
            BackgroundColor(theme::bevel_lo().with_alpha(0.6)),
            Visibility::Visible,
            GlobalZIndex(5),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    let panel = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_l()),
                padding: UiRect::all(px(theme::space_xl())),
                border: UiRect::all(px(theme::bevel_width())),
                width: px(PANEL_WIDTH),
                max_width: percent(90),
                ..default()
            },
            BackgroundColor(theme::panel()),
            BorderColor {
                top: theme::bevel_hi(),
                left: theme::bevel_hi(),
                bottom: theme::bevel_lo(),
                right: theme::bevel_lo(),
            },
            ChildOf(root),
        ))
        .id();
    let header = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    commands.spawn((
        Text::new(tr(PAUSE_TITLE)),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_xl()).into(),
            ..default()
        },
        TextColor(theme::text()),
        ChildOf(header),
    ));
    if let Some(origin) = origin {
        commands.spawn((
            Text::new(origin.name()),
            TextFont {
                font: font.clone().into(),
                font_size: px(theme::font_s()).into(),
                ..default()
            },
            TextColor(theme::muted()),
            // a long name without spaces breaks rather than leave the panel
            TextLayout::linebreak(LineBreak::WordOrCharacter),
            ChildOf(header),
        ));
    }
    let column = commands
        .spawn((
            ArrowNav,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let mut first = None;
    // the performance report's button after Settings, while it records; those of the waiting
    // room after Back to game
    let list = if bench {
        &BENCH_PAUSE_BUTTONS[..]
    } else {
        pause_buttons(origin)
    };
    let buttons = list.iter().flat_map(|&action| {
        let report =
            (recording && action == PauseButton::Settings).then_some(PauseButton::PerfReport);
        let waiting = (room.is_some() && action == PauseButton::BackToGame)
            .then_some([PauseButton::Ready, PauseButton::BackToLobby])
            .into_iter()
            .flatten();
        std::iter::once(action).chain(report).chain(waiting)
    });
    for action in buttons {
        let label = match room {
            Some(room) if action == PauseButton::Ready => ready_label(room.ready),
            _ => action.label(),
        };
        let mut entity = commands.spawn((
            button(label, ButtonVariant::Default, font.clone()),
            action,
            observe(act_on_pause_button),
            ChildOf(column),
        ));
        if first.is_none() {
            entity.insert(AutoFocus);
            first = Some(entity.id());
        }
        if action.leaves() {
            entity
                .entry::<Node>()
                .and_modify(|mut node| node.margin = UiRect::top(px(theme::space_l())));
        }
        if action == PauseButton::Friends {
            // the code and its copy, shown while the world is open (`show_friends_hosting`)
            commands.spawn((
                FriendsCode,
                Text::new(""),
                TextFont {
                    font: font.clone().into(),
                    font_size: px(theme::font_l()).into(),
                    ..default()
                },
                TextColor(theme::accent()),
                Node {
                    display: Display::None,
                    align_self: AlignSelf::Center,
                    ..default()
                },
                ChildOf(column),
            ));
            commands
                .spawn((
                    button(
                        PauseButton::CopyCode.label(),
                        ButtonVariant::Default,
                        font.clone(),
                    ),
                    PauseButton::CopyCode,
                    observe(act_on_pause_button),
                    ChildOf(column),
                ))
                .insert(TabIndex(-1))
                .entry::<Node>()
                .and_modify(|mut node| node.display = Display::None);
        }
    }
    commands.spawn((
        hint_bar(&PAUSE_HINTS, font, assets.load(MONO_FONT_PATH)),
        ChildOf(root),
    ));
    keep_focus_inside(commands, root, first);
}

/// What the panel of the rules opened from the pause menu shows: the rules of the world and its
/// features, as the server told them (`AuthRegisterResponse`).
#[derive(SystemParam)]
pub(crate) struct RulesOfTheWorld<'w, 's> {
    rules: Option<Res<'w, WorldRules>>,
    features: Option<Res<'w, ActiveFeatures>>,
    paths: Option<Res<'w, GameFolderPaths>>,
    panels: Query<'w, 's, (), With<RulesPanel>>,
}

impl RulesOfTheWorld<'_, '_> {
    /// The rules editor of the panel, `editable` by the host.
    fn editor_spec(&self, editable: bool) -> RulesEditorSpec {
        let features = self.features.as_deref().cloned().unwrap_or_default();
        let catalog = self
            .paths
            .as_deref()
            .map_or_else(Catalog::default, |paths| {
                Catalog::load(&paths.assets_folder_path)
            });
        let preset = catalog.preset_rules(&features);
        RulesEditorSpec {
            rules: self.rules.as_deref().copied().unwrap_or_default(),
            preset,
            features,
            editable,
        }
    }
}

/// The line of the pause menu that shows the code of the world open to friends.
#[derive(Component)]
struct FriendsCode;

/// What the buttons of the world open to friends work on.
#[derive(SystemParam)]
pub(crate) struct FriendsControls<'w> {
    friends: Option<ResMut<'w, FriendsHosting>>,
    account: Option<Res<'w, Account>>,
    server: Option<Res<'w, LocalServerAddress>>,
    solo: Option<Res<'w, LocalSoloHost>>,
    clipboard: Option<ResMut<'w, Clipboard>>,
}

/// Opens the world to friends with the account, or closes it; copies its code.
fn act_on_friends(
    action: PauseButton,
    controls: &mut FriendsControls,
    commands: &mut Commands,
    assets: &AssetServer,
) {
    let Some(friends) = controls.friends.as_deref_mut() else {
        return;
    };
    let toast = |commands: &mut Commands, text: &str, kind| {
        show_toast(commands, text, kind, assets.load(FONT_PATH));
    };
    match (action, &*friends) {
        (PauseButton::Friends, FriendsHosting::Closed) => {
            match (controls.account.as_deref(), controls.server.as_deref()) {
                (Some(Account::LoggedIn(file)), Some(server)) => {
                    open_to_friends(friends, file, server.0);
                }
                (Some(Account::LoggedIn(_)), None) => {}
                _ => toast(commands, tr("friends.log_in"), ToastKind::Info),
            }
        }
        (PauseButton::Friends, FriendsHosting::Open { .. }) => {
            close_to_friends(
                friends,
                controls.solo.as_deref(),
                controls.account.as_deref(),
            );
        }
        (PauseButton::CopyCode, FriendsHosting::Open { code, .. }) => {
            let copied = controls
                .clipboard
                .as_deref_mut()
                .is_some_and(|clipboard| clipboard.set_text(code.clone()).is_ok());
            if copied {
                toast(commands, tr("friends.copied"), ToastKind::Info);
            } else {
                toast(commands, tr("friends.copy_failed"), ToastKind::Error);
            }
        }
        _ => {}
    }
}

/// Keeps the buttons of the world open to friends in step with it: the label of Open to
/// friends, the code and its Copy button, shown while it is open.
fn show_friends_hosting(
    friends: Res<FriendsHosting>,
    added: Query<(), Added<FriendsCode>>,
    buttons: Query<(Entity, &PauseButton)>,
    mut lines: Query<(&mut Text, &mut Node), With<FriendsCode>>,
    mut nodes: Query<&mut Node, Without<FriendsCode>>,
    mut commands: Commands,
) {
    if !friends.is_changed() && added.is_empty() {
        return;
    }
    let code = friends.code();
    for (mut text, mut node) in &mut lines {
        text.0 = code
            .map(|code| trf("friends.code", &[("code", &code)]))
            .unwrap_or_default();
        node.display = if code.is_some() {
            Display::Flex
        } else {
            Display::None
        };
    }
    for (entity, &action) in &buttons {
        match action {
            PauseButton::Friends => {
                let label = match &*friends {
                    FriendsHosting::Closed => tr("friends.open"),
                    FriendsHosting::Opening(_) => tr("friends.opening"),
                    FriendsHosting::Open { .. } => tr("friends.close"),
                };
                commands.entity(entity).queue(set_label(label));
            }
            PauseButton::CopyCode => {
                if let Ok(mut node) = nodes.get_mut(entity) {
                    node.display = if code.is_some() {
                        Display::Flex
                    } else {
                        Display::None
                    };
                }
                // a hidden button would still take Tab
                commands
                    .entity(entity)
                    .insert(TabIndex(if code.is_some() { 0 } else { -1 }));
            }
            _ => {}
        }
    }
}

/// Carries out the button of the pause menu that was activated. The death screen has the
/// leaving one too.
#[allow(clippy::too_many_arguments)]
pub(crate) fn act_on_pause_button(
    event: On<Activate>,
    buttons: Query<&PauseButton>,
    menus: Query<Entity, With<PauseMenu>>,
    settings: Query<(), With<SettingsRoot>>,
    screens: Query<(), With<ProgressRoot>>,
    codex: Query<(), With<CodexRoot>>,
    (origin, bench): (
        Option<Res<SessionOrigin>>,
        Option<Res<crate::bench::BenchSession>>,
    ),
    saves: Option<Res<LocalSaves>>,
    mut client: ResMut<RenetClient>,
    mut game: ResMut<NextState<GameState>>,
    mut friends: FriendsControls,
    rules: RulesOfTheWorld,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Ok(action) = buttons.get(event.entity) else {
        return;
    };
    match action {
        PauseButton::Friends | PauseButton::CopyCode => {
            act_on_friends(*action, &mut friends, &mut commands, &assets);
        }
        PauseButton::BackToGame => {
            for menu in &menus {
                commands.entity(menu).insert(ClosePause);
            }
        }
        PauseButton::Ready => {
            commands.write_message(READY_COMMAND);
        }
        PauseButton::BackToLobby => {
            commands.write_message(LOBBY_COMMAND);
        }
        PauseButton::Progress => {
            if screens.is_empty() {
                let opener = event.entity;
                commands.queue(OpenProgress { opener });
            }
        }
        PauseButton::Codex => {
            if screens.is_empty() && codex.is_empty() {
                commands.queue(OpenCodex {
                    page: None,
                    opener: Some(event.entity),
                });
            }
        }
        PauseButton::FriendsList => {
            commands.trigger(crate::ui::menus::friends::OpenFriendsPanel {
                opener: Some(event.entity),
            });
        }
        PauseButton::Settings => {
            if settings.is_empty() {
                let opener = Some(event.entity);
                spawn_settings(&mut commands, &assets, SettingsContext::Game, opener);
            }
        }
        PauseButton::Rules => {
            if rules.panels.is_empty() {
                let editable = origin.as_deref().is_some_and(SessionOrigin::is_world);
                let spec = rules.editor_spec(editable);
                spawn_rules_panel(&mut commands, &assets, spec, Some(event.entity));
            }
        }
        PauseButton::SaveNow => {
            send_save_request_to_server(&mut client);
            // the embedded server counts its saves: the button waits for this one
            if let Some(saves) = saves {
                commands.insert_resource(SaveNow {
                    from: saves.0.get(),
                    failures: saves.0.failures(),
                    since: Instant::now(),
                });
                commands
                    .entity(event.entity)
                    .queue(set_label(tr(SAVING)))
                    .insert(InteractionDisabled);
            }
        }
        PauseButton::PerfReport => {
            commands.trigger(crate::perf_report::WriteReport("asked from the game menu"));
        }
        PauseButton::SaveAndQuit => commands.trigger(LeaveGame),
        PauseButton::BenchLeave => {
            // to the bench's menu, even from a game reached through the lobby
            commands.remove_resource::<crate::bench::BenchLobby>();
            commands.trigger(LeaveGame);
        }
        PauseButton::BenchRestart => {
            if let Some(bench) = bench {
                commands.insert_resource(crate::bench::BenchAutostart(bench.game.clone()));
            }
            commands.trigger(LeaveGame);
        }
        PauseButton::Disconnect => {
            if let Some(origin) = origin {
                end_session(&mut commands, &mut game, &origin, None);
            }
        }
    }
}

/// The label of Ready in the pause menu: Ready, or Not ready to take it back.
fn ready_label(ready: bool) -> &'static str {
    if ready {
        tr("waiting_room.unready")
    } else {
        tr("waiting_room.ready")
    }
}

/// Keeps Ready of the pause menu in step with the waiting room: its label follows the player's
/// vote, and once the round started, the buttons of the room are disabled.
fn label_ready_button(
    room: Res<WaitingRoom>,
    buttons: Query<(Entity, &PauseButton)>,
    mut commands: Commands,
) {
    for (entity, &action) in &buttons {
        match (&room.0, action) {
            (Some(room), PauseButton::Ready) => {
                commands
                    .entity(entity)
                    .queue(set_label(ready_label(room.ready)));
            }
            (None, PauseButton::Ready | PauseButton::BackToLobby) => {
                commands.entity(entity).insert(InteractionDisabled);
            }
            _ => {}
        }
    }
}

/// Says in a toast whether the save asked by "Save now" was written, and gives the button back.
/// A menu opened again while the world is being saved shows the button waiting. A failure it
/// told, even one it gave up waiting for, is told: the autosave watch does not tell it again.
fn watch_save_now(
    save: Res<SaveNow>,
    saves: Res<LocalSaves>,
    autosaves: Option<ResMut<AutosaveWatch>>,
    buttons: Query<(Entity, &PauseButton, Has<InteractionDisabled>)>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let failed = saves.0.failures() > save.failures;
    let outcome = save_outcome(save.from, saves.0.get(), failed, save.since.elapsed());
    for (entity, &action, disabled) in &buttons {
        if action != PauseButton::SaveNow {
            continue;
        }
        let mut button = commands.entity(entity);
        match outcome {
            None if !disabled => {
                button
                    .queue(set_label(tr(SAVING)))
                    .insert(InteractionDisabled);
            }
            None => {}
            Some(_) => {
                button
                    .queue(set_label(action.label()))
                    .remove::<InteractionDisabled>();
            }
        }
    }
    let Some(saved) = outcome else {
        return;
    };
    let (text, kind) = if saved {
        (tr(WORLD_SAVED), ToastKind::Info)
    } else {
        if let Some(mut autosaves) = autosaves {
            autosaves.told = true;
            autosaves.failed = saves.0.failures();
        }
        (tr(SAVE_FAILED), ToastKind::Error)
    };
    show_toast(&mut commands, text, kind, load_font(&assets));
    commands.remove_resource::<SaveNow>();
}

/// While the game is left for the title, the pause menu waits: every button is disabled, the
/// leaving one reads "Saving...", and its hints, which no key follows any more, are hidden.
fn show_leaving(
    buttons: Query<(Entity, &PauseButton), Without<InteractionDisabled>>,
    menus: Query<&Children, With<PauseMenu>>,
    mut hints: Query<&mut Visibility, With<HintBar>>,
    mut commands: Commands,
) {
    for (entity, &action) in &buttons {
        let mut button = commands.entity(entity);
        button.insert(InteractionDisabled);
        if action == PauseButton::SaveAndQuit {
            button.queue(set_label(tr(SAVING)));
        }
    }
    for children in &menus {
        let mut bars = hints.iter_many_mut(children);
        while let Some(mut visibility) = bars.fetch_next() {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Watches the saves of the world entered, if the embedded server counts them. A server session
/// watches none: the saves left from a world played earlier are not its own.
fn watch_the_saves_of_the_world(
    saves: Option<Res<LocalSaves>>,
    origin: Option<Res<SessionOrigin>>,
    mut commands: Commands,
) {
    let Some(saves) = saves else {
        return;
    };
    if let Some(SessionOrigin::Server { .. }) = origin.as_deref() {
        return;
    }
    commands.insert_resource(AutosaveWatch {
        saved: saves.0.get(),
        failed: saves.0.failures(),
        saves: saves.0.clone(),
        told: false,
    });
}

/// Says in an error toast that the world could not be saved, at the first failed save after one
/// written (or since the game began): a disk that keeps failing is told once, not at every
/// autosave. A failure while "Save now" waits is told by it, except while leaving, when "Save
/// now" says nothing any more. Once the saves are forgotten, their server joined, the watch reads
/// them a last time and goes.
fn watch_autosaves(
    mut watch: ResMut<AutosaveWatch>,
    local_saves: Option<Res<LocalSaves>>,
    save_now: Option<Res<SaveNow>>,
    leaving: Option<Res<Leaving>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let (saved, failed) = (watch.saves.get(), watch.saves.failures());
    if saved > watch.saved {
        watch.told = false;
    }
    if failed > watch.failed && !watch.told {
        watch.told = true;
        if save_now.is_none() || leaving.is_some() {
            show_toast(
                &mut commands,
                crate::i18n::tr(SAVE_FAILED),
                ToastKind::Error,
                load_font(&assets),
            );
        }
    }
    watch.saved = saved;
    watch.failed = failed;
    if local_saves.is_none() {
        commands.remove_resource::<AutosaveWatch>();
    }
}

/// Closes the pause menu asked to close; nothing has the focus in the game.
fn close_pause_menu(
    menus: Query<Entity, (With<PauseMenu>, With<ClosePause>)>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    for menu in &menus {
        commands.entity(menu).despawn();
        focus.clear();
    }
}

/// Hides the hotbar, its item name and the minimap under the overlays: nothing there concerns
/// them, and the hint bar would cover the hotbar in part.
fn hide_hud_under_menus(
    overlays: Overlays,
    mut hud: Query<&mut Visibility, Or<(With<HudBottom>, With<MinimapRoot>)>>,
) {
    let shown = if overlay_open(overlays) {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut visibility in &mut hud {
        visibility.set_if_neq(shown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::hud::chat::{ChatLine, ChatLines};
    use crate::ui::hud::reticle::Reticle;
    use crate::ui::quit::quit_plugin;
    use bevy::state::app::StatesPlugin;
    use bevy::window::WindowCloseRequested;
    use std::collections::BTreeMap;

    fn app(ui_mode: UIMode) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Font>()
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<InputFocusVisible>()
            .init_resource::<KeyCapture>()
            .insert_resource(KeyMap {
                map: BTreeMap::from([(GameAction::Escape, vec![KeyCode::Escape])]),
            })
            .insert_resource(ui_mode)
            .add_systems(Update, toggle_pause_menu)
            .add_systems(PostUpdate, close_pause_menu);
        app.world_mut().spawn((InventoryRoot, Visibility::Visible));
        crate::i18n::on_the_test_thread(&mut app);
        app
    }

    /// Presses Escape anew: the input is not cleared between the updates of a bare app.
    fn press_escape(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::Escape);
    }

    fn menus(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<PauseMenu>>()
            .iter(app.world())
            .count()
    }

    fn inventory(app: &mut App) -> Visibility {
        *app.world_mut()
            .query_filtered::<&Visibility, With<InventoryRoot>>()
            .single(app.world())
            .unwrap()
    }

    /// The buttons of the pause menu from the top, with their label and whether each is
    /// disabled. The column also holds the line of the code of a world open to friends, which
    /// is no button.
    fn pause_menu_buttons(app: &mut App) -> Vec<(PauseButton, String, bool)> {
        let world = app.world_mut();
        let column: Vec<Entity> = world
            .query_filtered::<&Children, With<ArrowNav>>()
            .single(world)
            .unwrap()
            .to_vec();
        column
            .into_iter()
            .filter_map(|child| {
                let button = world.entity(child);
                Some((
                    *button.get::<PauseButton>()?,
                    button.get::<AccessibleLabel>().unwrap().0.to_string(),
                    button.contains::<InteractionDisabled>(),
                ))
            })
            .collect()
    }

    #[test]
    fn in_a_waiting_room_the_pause_menu_offers_ready_and_back_to_lobby() {
        let mut app = app(UIMode::Closed);
        let room = |ready| {
            WaitingRoom(Some(WaitingRoomView {
                title: "Arena".to_string(),
                ready,
                ..Default::default()
            }))
        };
        app.insert_resource(room(false))
            .add_systems(Update, label_ready_button.after(toggle_pause_menu));
        open_pause_menu(&mut app);
        let buttons = pause_menu_buttons(&mut app);
        let actions: Vec<_> = buttons.iter().map(|(action, ..)| *action).collect();
        assert_eq!(
            actions[..3],
            [
                PauseButton::BackToGame,
                PauseButton::Ready,
                PauseButton::BackToLobby
            ]
        );
        assert_eq!(buttons[1].1, "Ready");
        assert_eq!(buttons[2].1, "Back to lobby");
        // the vote changes the label; the start of the round disables both
        app.insert_resource(room(true));
        app.update();
        app.update();
        assert_eq!(pause_menu_buttons(&mut app)[1].1, "Not ready");
        app.insert_resource(WaitingRoom(None));
        app.update();
        app.update();
        let buttons = pause_menu_buttons(&mut app);
        assert!(buttons[1].2 && buttons[2].2, "{buttons:?}");
        assert!(!buttons[0].2);
    }

    #[test]
    fn a_world_and_a_server_offer_their_own_buttons() {
        use PauseButton::*;
        let world = SessionOrigin::World {
            name: "Survie".to_string(),
        };
        let server = SessionOrigin::Server {
            name: "Local".to_string(),
            ip: "127.0.0.1".to_string(),
            address: "127.0.0.1:8000".parse().unwrap(),
            realm: None,
            network: None,
        };
        let solo = [
            BackToGame,
            Progress,
            Codex,
            Settings,
            Rules,
            FriendsList,
            Friends,
            SaveNow,
            SaveAndQuit,
        ];
        assert_eq!(pause_buttons(Some(&world)), solo);
        assert_eq!(pause_buttons(None), solo);
        assert_eq!(
            pause_buttons(Some(&server)),
            [
                BackToGame,
                Progress,
                Codex,
                Settings,
                Rules,
                FriendsList,
                Disconnect
            ]
        );
        let labels = [
            BackToGame,
            Progress,
            Settings,
            SaveNow,
            SaveAndQuit,
            Disconnect,
        ]
        .map(PauseButton::label);
        assert_eq!(
            labels,
            [
                "Back to game",
                "Progress",
                "Settings",
                "Save now",
                "Save and quit to title",
                "Disconnect"
            ]
        );
    }

    #[test]
    fn a_save_is_told_once_written_or_after_ten_seconds() {
        let s = Duration::from_secs;
        assert_eq!(save_outcome(5, 5, false, s(1)), None);
        assert_eq!(save_outcome(5, 6, false, s(1)), Some(true));
        assert_eq!(save_outcome(5, 5, false, s(10)), Some(false));
        assert_eq!(save_outcome(5, 6, false, s(11)), Some(true));
    }

    #[test]
    fn a_failed_save_is_told_at_once_unless_another_save_was_written() {
        let s = Duration::from_secs;
        assert_eq!(save_outcome(5, 5, true, s(1)), Some(false));
        assert_eq!(save_outcome(5, 6, true, s(1)), Some(true));
    }

    /// An app in the game with the systems of the pause menu, and a save asked by "Save now" that
    /// is not written yet.
    fn saving_app(saves: &SaveCounter) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Font>()
            .insert_state(GameState::Game)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .init_resource::<InputFocusVisible>()
            .init_resource::<KeyCapture>()
            .insert_resource(KeyMap {
                map: BTreeMap::from([(GameAction::Escape, vec![KeyCode::Escape])]),
            })
            .insert_resource(UIMode::Closed)
            .init_resource::<crate::camera::staging::CameraAway>()
            .insert_resource(LocalSaves(saves.clone()))
            .insert_resource(SaveNow {
                from: saves.get(),
                failures: saves.failures(),
                since: Instant::now(),
            })
            .add_plugins(pause_plugin);
        crate::i18n::on_the_test_thread(&mut app);
        app
    }

    /// Opens the pause menu with Escape, then lets go of the key.
    fn open_pause_menu(app: &mut App) {
        press_escape(app);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    /// The label of "Save now", and whether it is disabled.
    fn save_now(app: &mut App) -> (String, bool) {
        let world = app.world_mut();
        let (label, disabled, children) = world
            .query::<(
                &PauseButton,
                &AccessibleLabel,
                Has<InteractionDisabled>,
                &Children,
            )>()
            .iter(world)
            .find(|(action, ..)| **action == PauseButton::SaveNow)
            .map(|(_, label, disabled, children)| (label.0.clone(), disabled, children[0]))
            .unwrap();
        assert_eq!(world.get::<Text>(children).unwrap().0, label);
        (label, disabled)
    }

    #[test]
    fn a_menu_opened_while_saving_shows_save_now_waiting_from_its_first_frame() {
        let mut app = saving_app(&SaveCounter::default());
        open_pause_menu(&mut app);
        assert_eq!(save_now(&mut app), (tr(SAVING).to_string(), true));
    }

    /// The flake this guards against, made certain: Bevy runs the systems of an app on the
    /// threads of the compute pool, shared by every test of the process, and a test thread
    /// waiting in a scope of that pool runs them too. One in another language
    /// (`i18n::in_language`, which sets the language of its thread) spelt the texts of the pause
    /// menu of another test. Here every thread of the pool is held, and a thread in French waits
    /// in a scope of the pool while the menu opens: the menu's app runs its systems on its own
    /// thread (`i18n::on_the_test_thread`), and speaks English. Run alone: it holds the pool.
    #[test]
    #[ignore = "a repro that holds the threads of the compute pool: run it alone, with --ignored"]
    fn a_thread_in_another_language_never_spells_the_menu_of_a_test() {
        use bevy::tasks::{ComputeTaskPool, TaskPool};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;
        let pool = ComputeTaskPool::get_or_init(TaskPool::default);
        let threads = pool.thread_num();
        let (held, release) = (
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let french = {
            let (held, release) = (held.clone(), release.clone());
            std::thread::spawn(move || {
                let me = std::thread::current().id();
                crate::i18n::in_language(crate::i18n::Language::French, || {
                    ComputeTaskPool::get().scope(|scope| {
                        for _ in 0..threads {
                            let (held, release) = (held.clone(), release.clone());
                            scope.spawn(async move {
                                // this thread hands the task back, a thread of the pool holds it
                                while std::thread::current().id() == me {
                                    bevy::tasks::futures_lite::future::yield_now().await;
                                }
                                held.fetch_add(1, Ordering::SeqCst);
                                while !release.load(Ordering::SeqCst) {
                                    std::thread::yield_now();
                                }
                            });
                        }
                    });
                });
            })
        };
        let start = std::time::Instant::now();
        while held.load(Ordering::SeqCst) < threads {
            assert!(start.elapsed().as_secs() < 30, "the pool was not held");
            std::thread::yield_now();
        }

        let mut app = saving_app(&SaveCounter::default());
        open_pause_menu(&mut app);
        let label = save_now(&mut app);
        release.store(true, Ordering::SeqCst);
        french.join().unwrap();

        assert_eq!(label, (tr(SAVING).to_string(), true));
    }

    #[test]
    fn a_failed_save_says_so_at_once_and_gives_save_now_back() {
        let saves = SaveCounter::default();
        let mut app = saving_app(&saves);
        open_pause_menu(&mut app);

        saves.bump_failure();
        app.update();

        assert_eq!(save_now(&mut app), ("Save now".to_string(), false));
        assert!(!app.world().contains_resource::<SaveNow>());
        let world = app.world_mut();
        let alerts: Vec<Option<String>> = world
            .query::<&AccessibilityNode>()
            .iter(world)
            .filter(|node| node.role() == Role::Alert)
            .map(|node| node.label().map(str::to_string))
            .collect();
        assert_eq!(alerts, [Some(tr(SAVE_FAILED).to_string())]);
    }

    /// The labels of the toasts of `role` shown.
    fn toasts(app: &mut App, role: Role) -> Vec<Option<String>> {
        let world = app.world_mut();
        world
            .query::<&AccessibilityNode>()
            .iter(world)
            .filter(|node| node.role() == role)
            .map(|node| node.label().map(str::to_string))
            .collect()
    }

    #[test]
    fn while_leaving_the_pause_menu_waits_and_escape_does_nothing() {
        let mut app = saving_app(&SaveCounter::default());
        app.world_mut().remove_resource::<SaveNow>();
        open_pause_menu(&mut app);
        app.world_mut().insert_resource(Leaving {
            since: Instant::now(),
        });
        app.update();

        let world = app.world_mut();
        let buttons: Vec<(PauseButton, bool)> = world
            .query::<(&PauseButton, Has<InteractionDisabled>)>()
            .iter(world)
            .map(|(&action, disabled)| (action, disabled))
            .collect();
        assert!(!buttons.is_empty());
        assert!(buttons
            .iter()
            .any(|&(action, _)| action == PauseButton::SaveAndQuit));
        assert!(buttons.iter().all(|&(_, disabled)| disabled), "{buttons:?}");
        let leave = world
            .query::<(&PauseButton, &AccessibleLabel)>()
            .iter(world)
            .find(|(action, _)| **action == PauseButton::SaveAndQuit)
            .map(|(_, label)| label.0.clone());
        assert_eq!(leave.as_deref(), Some(tr(SAVING)));
        let hints = world
            .query_filtered::<&Visibility, With<HintBar>>()
            .single(world)
            .unwrap();
        assert_eq!(*hints, Visibility::Hidden);

        press_escape(&mut app);
        app.update();
        app.update();
        assert_eq!(menus(&mut app), 1);
    }

    #[test]
    fn leaving_never_gives_save_now_back() {
        let saves = SaveCounter::default();
        let mut app = saving_app(&saves);
        open_pause_menu(&mut app);
        app.world_mut().insert_resource(Leaving {
            since: Instant::now(),
        });

        saves.bump();
        app.update();

        assert_eq!(save_now(&mut app), (tr(SAVING).to_string(), true));
        assert_eq!(toasts(&mut app, Role::Status), []);
    }

    #[test]
    fn a_failing_autosave_is_told_once_until_a_save_is_written() {
        let saves = SaveCounter::default();
        let mut app = saving_app(&saves);
        app.world_mut().remove_resource::<SaveNow>();
        app.update();
        let failed = Some(tr(SAVE_FAILED).to_string());

        saves.bump_failure();
        app.update();
        assert_eq!(toasts(&mut app, Role::Alert), std::slice::from_ref(&failed));
        // the disk still fails at the next autosave: nothing new to say
        saves.bump_failure();
        app.update();
        assert_eq!(toasts(&mut app, Role::Alert).len(), 1);

        saves.bump();
        app.update();
        saves.bump_failure();
        app.update();
        assert_eq!(toasts(&mut app, Role::Alert).len(), 2);

        // a failure while Save now waits is told by Save now, once
        saves.bump();
        app.update();
        app.world_mut().insert_resource(SaveNow {
            from: saves.get(),
            failures: saves.failures(),
            since: Instant::now(),
        });
        saves.bump_failure();
        app.update();
        assert_eq!(
            toasts(&mut app, Role::Alert),
            [failed.clone(), failed.clone(), failed]
        );
        assert!(!app.world().contains_resource::<SaveNow>());
    }

    /// Save now gave up waiting and said the save failed: the failure that comes in later is
    /// the same one, and is not told again.
    #[test]
    fn a_failure_told_by_save_now_is_not_told_again() {
        let saves = SaveCounter::default();
        let mut app = saving_app(&saves);
        app.world_mut().remove_resource::<SaveNow>();
        app.update();
        app.world_mut().insert_resource(SaveNow {
            from: saves.get(),
            failures: saves.failures(),
            since: Instant::now() - SAVE_TIMEOUT,
        });
        app.update();
        let failed = Some(tr(SAVE_FAILED).to_string());
        assert_eq!(toasts(&mut app, Role::Alert), std::slice::from_ref(&failed));

        saves.bump_failure();
        app.update();
        assert_eq!(toasts(&mut app, Role::Alert), std::slice::from_ref(&failed));
    }

    /// The card shown while quitting is an overlay as the pause menu: the hotbar, the reticle and
    /// the chat lines over the game hide in the frame it shows.
    #[test]
    fn the_quitting_card_hides_the_hud_the_reticle_and_the_chat_lines() {
        let mut app = saving_app(&SaveCounter::default());
        app.world_mut().remove_resource::<SaveNow>();
        app.add_message::<WindowCloseRequested>()
            .insert_resource(SessionOrigin::World {
                name: "Survie".to_string(),
            })
            .add_plugins(quit_plugin);
        let hud = app
            .world_mut()
            .spawn((HudBottom, Visibility::Inherited))
            .id();
        let reticle = app.world_mut().spawn((Reticle, Visibility::Inherited)).id();
        let text = app.world_mut().spawn(TextColor(theme::text())).id();
        let line = app
            .world_mut()
            .spawn((
                ChatLine {
                    received: Instant::now(),
                },
                Visibility::Inherited,
                BackgroundColor(Color::NONE),
            ))
            .add_child(text)
            .id();
        app.world_mut().spawn(ChatLines).add_child(line);
        app.update();
        let visibility =
            |app: &App, entity: Entity| *app.world().get::<Visibility>(entity).unwrap();
        assert_eq!(visibility(&app, line), Visibility::Visible);

        let window = app.world_mut().spawn_empty().id();
        app.world_mut()
            .write_message(WindowCloseRequested { window });
        app.update();

        let world = app.world_mut();
        assert_eq!(
            world
                .query_filtered::<(), With<QuittingCard>>()
                .iter(world)
                .count(),
            1
        );
        assert_eq!(visibility(&app, hud), Visibility::Hidden);
        assert_eq!(visibility(&app, reticle), Visibility::Hidden);
        assert_eq!(visibility(&app, line), Visibility::Inherited);
    }

    /// The saves of a world played earlier are not the server's: a server session watches none.
    #[test]
    fn a_server_session_watches_no_saves() {
        let mut app = saving_app(&SaveCounter::default());
        app.world_mut().remove_resource::<SaveNow>();
        app.insert_resource(SessionOrigin::Server {
            name: "Friends".to_string(),
            ip: "127.0.0.1".to_string(),
            address: "127.0.0.1:8000".parse().unwrap(),
            realm: None,
            network: None,
        });
        app.update();
        assert!(!app.world().contains_resource::<AutosaveWatch>());
    }

    /// The last save of a world left fails as its server finishes in the menus: the failure is
    /// told, then the watch goes with the saves of the server joined.
    #[test]
    fn the_last_failed_save_of_a_server_joined_is_told_then_the_watch_goes() {
        let saves = SaveCounter::default();
        let mut app = saving_app(&saves);
        app.world_mut().remove_resource::<SaveNow>();
        app.update();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        app.update();

        saves.bump_failure();
        app.world_mut().remove_resource::<LocalSaves>();
        app.update();
        assert_eq!(
            toasts(&mut app, Role::Alert),
            [Some(tr(SAVE_FAILED).to_string())]
        );
        assert!(!app.world().contains_resource::<AutosaveWatch>());
    }

    #[test]
    fn escape_opens_the_pause_menu_during_gameplay() {
        let mut app = app(UIMode::Closed);
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 1);
    }

    #[test]
    fn escape_closes_the_inventory_instead_of_opening_the_pause_menu() {
        let mut app = app(UIMode::Opened);
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 0);
        assert_eq!(inventory(&mut app), Visibility::Hidden);
    }

    #[test]
    fn escape_while_typing_does_not_open_the_pause_menu() {
        let mut app = app(UIMode::Typing);
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 0);
    }

    #[test]
    fn escape_with_the_settings_open_leaves_the_pause_menu_open() {
        let mut app = app(UIMode::Opened);
        app.world_mut().spawn(PauseMenu);
        app.world_mut().spawn(SettingsRoot {
            context: SettingsContext::Game,
            restore_focus: None,
        });
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 1);
    }

    #[test]
    fn escape_closes_the_pause_menu_only_after_the_frame() {
        let mut app = app(UIMode::Closed);
        press_escape(&mut app);
        app.update();
        assert_eq!(menus(&mut app), 1);

        *app.world_mut().resource_mut::<UIMode>() = UIMode::Opened;
        press_escape(&mut app);
        app.world_mut().run_schedule(Update);
        // the systems of `Update` still see it open in the frame of the key
        assert_eq!(menus(&mut app), 1);
        app.world_mut().run_schedule(PostUpdate);
        assert_eq!(menus(&mut app), 0);
    }
}
