//! The pause menu, over the game, which goes on beneath it: one panel named after the world or
//! the server, with back to the game, the Journal, the settings and leaving, and for a world the
//! state of its save. The friends and, in a world of the player's own, Claude are buttons of the
//! top-right corner, the tools of the
//! developer mode a pill of the top-left one. Escape opens it during gameplay and closes it.

use crate::i18n::{tr, trf};
use web_time::{Duration, Instant};

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    camera::visibility::VisibilitySystems,
    ecs::system::SystemParam,
    input_focus::{tab_navigation::TabGroup, AutoFocus, FocusCause, InputFocus, InputFocusVisible},
    prelude::*,
    ui::InteractionDisabled,
    ui_widgets::{observe, Activate},
};
use bevy_renet::RenetClient;
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::SaveCounter;

use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::leave::{leaving, LeaveGame, Leaving};
use crate::network::save::send_save_request_to_server;
use crate::network::session::{end_session, SessionOrigin};
use crate::network::LocalSaves;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::{load_font, FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::chat::fade_chat_messages_system;
use crate::ui::hud::claude::button::{spawn_claude_button, ClaudeButton};
use crate::ui::hud::item_browser::browser_takes_escape;
use crate::ui::hud::minimap::MinimapRoot;
use crate::ui::hud::reticle::show_reticle;
use crate::ui::hud::waiting_room::{WaitingRoom, LOBBY_COMMAND, READY_COMMAND};
use crate::ui::hud::{HudBottom, InventoryRoot, UIMode, UiDialog};
use crate::ui::menus::death::DeathScreen;
use crate::ui::menus::journal::{JournalRoot, OpenJournal};
use crate::ui::menus::modal_open;
use crate::ui::menus::settings::controls::{key_label, KeyCapture};
use crate::ui::menus::settings::{close_settings, spawn_settings, SettingsContext, SettingsRoot};
use crate::ui::menus::worlds::day_of;
use crate::ui::quit::QuittingCard;
use crate::ui::settings::InterfaceSettings;
use crate::ui::theme;
use crate::ui::widgets::button::{button, set_label, ButtonVariant};
use crate::ui::widgets::corner_button::spawn_corner;
use crate::ui::widgets::dev_pill::{spawn_dev_pill, DevPill};
use crate::ui::widgets::focus::{keep_focus_inside, ArrowNav};
use crate::ui::widgets::friends_button::{spawn_friends_button, FriendsButton};
use crate::ui::widgets::hints::{hint_bar_of, HintBar, HINT_BAR_HEIGHT};
use crate::ui::widgets::text_field::{text_field_focused, TextFieldSystems};
use crate::ui::widgets::toast::{show_toast, ToastKind};
use crate::world::time::ClientTime;

/// What the pause menu is called to a screen reader, and its title when the session has no
/// name. Not "Paused": the server keeps ticking beneath it.
pub const PAUSE_TITLE: &str = "pause.title";

/// What Escape does in the pause menu, in its key hints.
const BACK_HINT: &str = "Back to game";
/// What the key of the Journal does, in the key hints.
const JOURNAL_HINT: &str = "Journal";
/// What the key of the friends does, in the key hints.
const FRIENDS_HINT: &str = "Friends";
/// What the key of the threads of Claude does, in the key hints.
const CLAUDE_HINT: &str = "Claude";

/// The label of "Save now", and of "Save and quit to title", while the world is being saved; the
/// state of the save meanwhile.
pub const SAVING: &str = "pause.saving";

/// The toast once the world is saved.
pub const WORLD_SAVED: &str = "pause.saved";

/// The toast when the world was not saved, or not in time; the state of the save since.
pub const SAVE_FAILED: &str = "pause.save_failed";

/// The state of the save of a world that wrote none since it was entered.
pub const NOT_SAVED: &str = "pause.not_saved";

/// How long "Save now" waits for the world to be written before saying it could not be saved.
pub const SAVE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a save is "just now".
const JUST_NOW: Duration = Duration::from_secs(5);

/// The width of the panel of the pause menu.
const PANEL_WIDTH: f32 = 320.0;
/// The side of the dot of the state of the save.
const SAVE_DOT: f32 = 10.0;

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
    /// Opens the Journal on the tab seen last (`ui/menus/journal.rs`): the progress, the Codex,
    /// the map and the rules of the world.
    Journal,
    Settings,
    /// Writes the performance report, while it records (`perf_report`); in the developer pill.
    PerfReport,
    /// The small button beside the state of the save of a world.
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
            PauseButton::Journal => tr("journal.title"),
            PauseButton::Settings => tr("settings.title"),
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
/// whether a failure was told since the last save written, when that save was seen, and whether
/// one failed since.
#[derive(Resource)]
struct AutosaveWatch {
    saves: SaveCounter,
    saved: u64,
    failed: u64,
    told: bool,
    last_saved: Option<Instant>,
    failing: bool,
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

/// What the pause menu says of the save of the world.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveState {
    /// A save was asked, or the world is left: it is being written.
    Saving,
    /// The last save failed.
    Failed,
    /// The last save was written that long ago.
    Saved(Duration),
    /// No save was written since the world was entered.
    NotYet,
}

/// The state of the save: `saving` while one is awaited, else `failing` when the last one
/// failed, else how long ago the last one was written, if one was.
pub fn save_state(saving: bool, failing: bool, since_saved: Option<Duration>) -> SaveState {
    match since_saved {
        _ if saving => SaveState::Saving,
        _ if failing => SaveState::Failed,
        Some(elapsed) => SaveState::Saved(elapsed),
        None => SaveState::NotYet,
    }
}

impl SaveState {
    /// The line of the pause menu: "Saved 12 s ago", in the largest whole unit.
    pub fn text(self) -> String {
        match self {
            SaveState::Saving => tr(SAVING).to_string(),
            SaveState::Failed => tr(SAVE_FAILED).to_string(),
            SaveState::NotYet => tr(NOT_SAVED).to_string(),
            SaveState::Saved(elapsed) if elapsed < JUST_NOW => tr("pause.saved_now").to_string(),
            SaveState::Saved(elapsed) => {
                let secs = elapsed.as_secs();
                let (n, key) = match secs {
                    0..60 => (secs, "pause.saved_seconds"),
                    60..3600 => (secs / 60, "pause.saved_minutes"),
                    _ => (secs / 3600, "pause.saved_hours"),
                };
                trf(key, &[("n", &n)])
            }
        }
    }

    /// The colour of the dot and of the line.
    fn color(self) -> Color {
        match self {
            SaveState::Saving => theme::accent(),
            SaveState::Failed => theme::danger(),
            SaveState::Saved(_) => theme::ok(),
            SaveState::NotYet => theme::muted(),
        }
    }
}

/// The buttons of the panel of the pause menu, top to bottom: a world's, or a server's
/// (Decision 2). A server is not the player's to save, and ignores a client's save request; the
/// small "Save now" of a world sits apart, beside the state of its save.
pub fn pause_buttons(origin: Option<&SessionOrigin>) -> &'static [PauseButton] {
    match origin {
        Some(SessionOrigin::Server { .. }) => &[
            PauseButton::BackToGame,
            PauseButton::Journal,
            PauseButton::Settings,
            PauseButton::Disconnect,
        ],
        Some(SessionOrigin::World { .. }) | None => &[
            PauseButton::BackToGame,
            PauseButton::Journal,
            PauseButton::Settings,
            PauseButton::SaveAndQuit,
        ],
    }
}

/// The buttons of the pause menu of a game of the bench (`crate::bench`): nothing to save, a
/// new world at will. Restart stays a button of the panel: the bench also opens from the command
/// line (`--bench`), without the developer mode and its pill.
pub const BENCH_PAUSE_BUTTONS: [PauseButton; 5] = [
    PauseButton::BackToGame,
    PauseButton::BenchRestart,
    PauseButton::Journal,
    PauseButton::Settings,
    PauseButton::BenchLeave,
];

/// Whether the pause menu shows the state of the save, and "Save now": in a world of the
/// player's own, which the bench is not.
pub fn offers_saving(origin: Option<&SessionOrigin>, bench: bool) -> bool {
    !bench && !matches!(origin, Some(SessionOrigin::Server { .. }))
}

/// The line under the name of the session: for a world, the game mode of the player and the day;
/// for a server, that it is one, and the round trip to it. Only what the client knows: a part it
/// does not know is left out.
pub fn pause_subtitle(
    origin: Option<&SessionOrigin>,
    mode: Option<GameMode>,
    day: Option<u64>,
    ping_ms: Option<u32>,
) -> String {
    let parts: Vec<String> = match origin {
        Some(SessionOrigin::Server { .. }) => [
            Some(tr("pause.server").to_string()),
            ping_ms.map(|ms| trf("pause.ping", &[("ms", &ms)])),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Some(SessionOrigin::World { .. }) => [
            mode.map(|mode| {
                tr(match mode {
                    GameMode::Survival => "worlds.mode.survival",
                    GameMode::Creative => "worlds.mode.creative",
                    GameMode::Adventure => "pause.mode.adventure",
                    GameMode::Spectator => "pause.mode.spectator",
                })
                .to_string()
            }),
            day.map(|day| trf("worlds.day", &[("day", &day)])),
        ]
        .into_iter()
        .flatten()
        .collect(),
        None => Vec::new(),
    };
    parts.join(" · ")
}

/// The key hints of the pause menu, as their keys and their action: Escape, then the keys of the
/// Journal, of the friends and of the threads of Claude, when the player has one for them.
pub fn pause_hints<'a>(
    journal_key: Option<&'a str>,
    friends_key: Option<&'a str>,
    claude_key: Option<&'a str>,
) -> Vec<(&'a str, &'static str)> {
    [
        Some(("Esc", BACK_HINT)),
        journal_key.map(|key| (key, JOURNAL_HINT)),
        friends_key.map(|key| (key, FRIENDS_HINT)),
        claude_key.map(|key| (key, CLAUDE_HINT)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// What the pause menu is made from: the session, what the client knows of it, and the settings
/// of the player.
#[derive(SystemParam)]
pub(crate) struct PauseContext<'w, 's> {
    origin: Option<Res<'w, SessionOrigin>>,
    bench: Option<Res<'w, crate::bench::BenchSession>>,
    recorder: Option<Res<'w, crate::perf_report::recorder::Recorder>>,
    graphics: Option<Res<'w, crate::world::GraphicsSettings>>,
    room: Option<Res<'w, WaitingRoom>>,
    interface: Option<Res<'w, InterfaceSettings>>,
    key_map: Option<Res<'w, KeyMap>>,
    time: Option<Res<'w, ClientTime>>,
    client: Option<Res<'w, RenetClient>>,
    link: Option<Res<'w, crate::network::friends::FriendLink>>,
    players: Query<'w, 's, &'static Player, With<CurrentPlayerMarker>>,
    assets: Res<'w, AssetServer>,
}

impl PauseContext<'_, '_> {
    /// The tools of the developer pill, in the developer mode: the performance report, while
    /// it records. None otherwise: the pill does not show.
    fn dev_tools(&self) -> Vec<PauseButton> {
        let developer = self.interface.as_ref().is_some_and(|i| i.developer_mode);
        let recording = self.recorder.is_some()
            && self
                .graphics
                .as_deref()
                .is_some_and(crate::perf_report::reports);
        if developer && recording {
            vec![PauseButton::PerfReport]
        } else {
            Vec::new()
        }
    }

    /// The line under the name of the session (`pause_subtitle`).
    fn subtitle(&self) -> String {
        let origin = self.origin.as_deref();
        let mode = self.players.single().ok().map(|player| player.game_mode);
        let day = self.time.as_ref().map(|time| day_of(time.0));
        let ping = self
            .client
            .as_ref()
            .filter(|client| client.is_connected())
            .map(|client| (client.rtt() * 1000.0).round() as u32);
        pause_subtitle(origin, mode, day, ping)
    }

    /// The first key of `action`, as the screen writes it.
    fn key(&self, action: GameAction) -> Option<String> {
        let keys = self.key_map.as_ref()?.map.get(&action)?;
        keys.first().map(|&key| key_label(key))
    }
}

pub fn pause_plugin(app: &mut App) {
    app.add_message::<PauseAsked>();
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
        (
            show_save_state.after(watch_save_now),
            sync_dev_pill,
            keep_the_focus_in_the_menu,
            show_friend_link_line.run_if(resource_exists::<crate::network::friends::FriendLink>),
        )
            .after(toggle_pause_menu)
            .run_if(any_with_component::<PauseMenu>),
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

/// The overlays the game's HUD hides under: the pause menu, the in-game settings, the Journal
/// (the progress, the Codex, the world map and the rules), the card shown while quitting, the
/// death screen, the results of a round, the profile and the Workshop. An overlay over the game
/// joins them here, so that the hotbar, the reticle and the chat lines all hide under it.
pub type Overlays<'w, 's> = Query<
    'w,
    's,
    (),
    Or<(
        With<PauseMenu>,
        With<SettingsRoot>,
        With<JournalRoot>,
        With<QuittingCard>,
        With<DeathScreen>,
        With<crate::ui::menus::round_results::RoundResultsRoot>,
        With<crate::ui::menus::profile::ProfileRoot>,
        With<crate::ui::menus::workshop::WorkshopRoot>,
        With<crate::ui::widgets::drawer::Drawer>,
    )>,
>;

/// Whether an overlay is open over the game.
pub fn overlay_open(overlays: Overlays) -> bool {
    !overlays.is_empty()
}

/// The screens that open over the pause menu, and take Escape and the focus for themselves: the
/// settings, the Journal, the profile, the Workshop and the drawers (the friends, Claude).
type OverPause<'w, 's> = Query<
    'w,
    's,
    (),
    Or<(
        With<SettingsRoot>,
        With<JournalRoot>,
        With<crate::ui::menus::profile::ProfileRoot>,
        With<crate::ui::menus::workshop::WorkshopRoot>,
        With<crate::ui::widgets::drawer::Drawer>,
    )>,
>;

/// Asks for the pause menu during gameplay, as Escape does, but never closes it: in a page, the
/// browser takes Escape for itself to release the pointer lock, and only says the lock was lost
/// (`web::page`).
#[derive(Message, Debug, Clone, Copy)]
pub struct PauseAsked;

/// Escape opens the pause menu during gameplay, closes the inventory, or asks the pause menu to
/// close. The settings and the Journal, over the pause menu or over the game, and a key slot
/// waiting for a key, take Escape for themselves. A pause asked (`PauseAsked`) opens it the same
/// way, and leaves it open.
#[allow(clippy::too_many_arguments)]
pub(crate) fn toggle_pause_menu(
    keys: Res<ButtonInput<KeyCode>>,
    mut asked: MessageReader<PauseAsked>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    capture: Res<KeyCapture>,
    menus: Query<Entity, With<PauseMenu>>,
    over: OverPause,
    mut inventory: Query<&mut Visibility, With<InventoryRoot>>,
    context: PauseContext,
    mut focus_visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    let escape = is_action_just_pressed(GameAction::Escape, &keys, &key_map);
    let asked = asked.read().count() > 0;
    if !escape && !asked {
        return;
    }
    if !over.is_empty() || capture.is_active() {
        return;
    }
    if let Ok(menu) = menus.single() {
        if escape {
            commands.entity(menu).insert(ClosePause);
        }
    } else if *ui_mode == UIMode::Closed {
        spawn_pause_menu(&mut commands, &context);
        // opened from the keyboard: the ring shows where Enter goes
        focus_visible.0 = true;
    } else if !escape {
        // a dialog is open: the game is not played
    } else if let Ok(mut inventory) = inventory.single_mut() {
        // the chat closes itself
        *inventory = Visibility::Hidden;
    }
}

/// The text of the state of the save of the world, in the pause menu.
#[derive(Component)]
pub struct SaveStateLine;

/// The line of the game menu that says how the game reaches the friends of the world, or the
/// friend's world: direct or through the relay.
#[derive(Component)]
pub struct FriendLinkLine;

/// Keeps [`FriendLinkLine`] in step while the menu shows.
fn show_friend_link_line(
    link: Res<crate::network::friends::FriendLink>,
    mut lines: Query<(&mut Text, &mut Node), With<FriendLinkLine>>,
) {
    let line = link.line();
    for (mut text, mut node) in &mut lines {
        let shown = line.as_deref().unwrap_or_default();
        if text.0 != shown {
            text.0 = shown.to_string();
        }
        let display = if line.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

/// The dot before the state of the save.
#[derive(Component)]
struct SaveStateDot;

/// Spawns the pause menu of the session of `context`, the focus on Back to game: the panel, the
/// key hints, the Friends and Claude buttons, and the developer pill when it has a tool to show. In the
/// waiting room of a mini-game, Ready and Back to lobby follow Back to game.
pub(crate) fn spawn_pause_menu(commands: &mut Commands, context: &PauseContext) {
    let assets = &context.assets;
    let origin = context.origin.as_deref();
    let bench = context.bench.is_some();
    let room = context.room.as_ref().and_then(|room| room.0.as_ref());
    let font: Handle<Font> = assets.load(FONT_PATH);
    let small = TextFont {
        font: font.clone().into(),
        font_size: px(theme::font_s()).into(),
        ..default()
    };
    let root = commands
        .spawn((
            PauseMenu,
            UiDialog,
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(tr(PAUSE_TITLE)),
            TabGroup::modal(),
            // the arrows go from the panel to the buttons of the corners
            ArrowNav,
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
    // the name of the world or of the server stands for a title
    let title = origin.map_or(tr(PAUSE_TITLE), |origin| origin.name());
    commands.spawn((
        Text::new(title),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_xl()).into(),
            ..default()
        },
        TextColor(theme::text()),
        // a long name without spaces breaks rather than leave the panel
        TextLayout::linebreak(LineBreak::WordOrCharacter),
        ChildOf(header),
    ));
    let subtitle = context.subtitle();
    if !subtitle.is_empty() {
        commands.spawn((
            Text::new(subtitle),
            small.clone(),
            TextColor(theme::muted()),
            ChildOf(header),
        ));
    }
    // in a world with friends: how the game reaches them (`show_friend_link_line`)
    let link = context.link.as_deref().and_then(|link| link.line());
    commands.spawn((
        FriendLinkLine,
        Text::new(link.clone().unwrap_or_default()),
        small.clone(),
        TextColor(theme::muted()),
        Node {
            display: if link.is_some() {
                Display::Flex
            } else {
                Display::None
            },
            ..default()
        },
        ChildOf(header),
    ));
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let mut first = None;
    // the buttons of the waiting room after Back to game
    let list = if bench {
        &BENCH_PAUSE_BUTTONS[..]
    } else {
        pause_buttons(origin)
    };
    let buttons = list.iter().flat_map(|&action| {
        let waiting = (room.is_some() && action == PauseButton::BackToGame)
            .then_some([PauseButton::Ready, PauseButton::BackToLobby])
            .into_iter()
            .flatten();
        std::iter::once(action).chain(waiting)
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
    }
    if offers_saving(origin, bench) {
        spawn_save_row(commands, panel, &font, small);
    }
    // Claude plays in the worlds of this computer only
    let claude = !bench && origin.is_none_or(SessionOrigin::is_world);
    let (journal_key, friends_key, claude_key) = (
        context.key(GameAction::OpenCodex),
        context.key(GameAction::OpenFriends),
        claude
            .then(|| context.key(GameAction::OpenThreads))
            .flatten(),
    );
    commands.spawn((
        hint_bar_of(
            &pause_hints(
                journal_key.as_deref(),
                friends_key.as_deref(),
                claude_key.as_deref(),
            ),
            font.clone(),
            assets.load(MONO_FONT_PATH),
        ),
        ChildOf(root),
    ));
    let corner = spawn_corner(commands, root);
    spawn_friends_button(commands, corner, font.clone());
    if claude {
        spawn_claude_button(commands, corner, font.clone());
    }
    spawn_dev_tools(commands, root, &context.dev_tools(), font);
    keep_focus_inside(commands, root, first);
}

/// Spawns, at the foot of `panel` under a line, the state of the save of the world
/// (`show_save_state` writes it) and the small "Save now" at its right.
fn spawn_save_row(commands: &mut Commands, panel: Entity, font: &Handle<Font>, small: TextFont) {
    let section = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    commands.spawn((
        Node {
            height: px(theme::bevel_width()),
            ..default()
        },
        BackgroundColor(theme::bevel_lo()),
        ChildOf(section),
    ));
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(section),
        ))
        .id();
    commands.spawn((
        SaveStateDot,
        Node {
            width: px(SAVE_DOT),
            height: px(SAVE_DOT),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(Color::NONE),
        ChildOf(row),
    ));
    // the line takes the room the button leaves, and wraps in it
    commands.spawn((
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            ..default()
        },
        ChildOf(row),
        children![(
            SaveStateLine,
            Text::default(),
            small,
            TextColor(theme::muted()),
        )],
    ));
    commands
        .spawn((
            button(
                PauseButton::SaveNow.label(),
                ButtonVariant::Default,
                font.clone(),
            ),
            PauseButton::SaveNow,
            observe(act_on_pause_button),
            ChildOf(row),
        ))
        // small: less room around a smaller label
        .queue(|mut button: EntityWorldMut| {
            if let Some(mut node) = button.get_mut::<Node>() {
                node.padding = UiRect::axes(px(theme::space_m()), px(theme::space_xs()));
                node.flex_shrink = 0.0;
            }
            let children: Vec<Entity> = button
                .get::<Children>()
                .map(|children| children.to_vec())
                .unwrap_or_default();
            button.world_scope(|world| {
                for child in children {
                    if let Some(mut font) = world.get_mut::<TextFont>(child) {
                        font.font_size = px(theme::font_s()).into();
                    }
                }
            });
        });
}

/// Spawns the developer pill of the pause menu `root` with a button per tool; nothing without a
/// tool to show.
fn spawn_dev_tools(
    commands: &mut Commands,
    root: Entity,
    tools: &[PauseButton],
    font: Handle<Font>,
) {
    if tools.is_empty() {
        return;
    }
    let labels: Vec<&str> = tools.iter().map(|tool| tool.label()).collect();
    let buttons = spawn_dev_pill(commands, root, &labels, font);
    for (button, &tool) in buttons.into_iter().zip(tools) {
        commands
            .entity(button)
            .insert((tool, observe(act_on_pause_button)));
    }
}

/// Keeps the developer pill of the open pause menu in step with the developer mode and with
/// what it has to show: turned on in the settings opened from the menu, the pill is there when
/// they close; the pills go away by themselves when it is turned off (`widgets::dev_pill`).
fn sync_dev_pill(
    menus: Query<(Entity, Option<&Children>), With<PauseMenu>>,
    pills: Query<(), With<DevPill>>,
    context: PauseContext,
    mut commands: Commands,
) {
    let tools = context.dev_tools();
    for (menu, children) in &menus {
        let shown: Vec<Entity> = children
            .into_iter()
            .flatten()
            .copied()
            .filter(|&child| pills.contains(child))
            .collect();
        match (tools.is_empty(), shown.is_empty()) {
            (false, true) => {
                spawn_dev_tools(&mut commands, menu, &tools, load_font(&context.assets));
            }
            (true, false) => {
                for pill in shown {
                    commands.entity(pill).despawn();
                }
            }
            _ => {}
        }
    }
}

/// Gives the focus back to the pause menu when nothing has it and no screen is open over it: a
/// screen opened over the menu by its key (the Journal, the friends) had no button to give the
/// focus back to, and the keyboard would be left without a way in.
fn keep_the_focus_in_the_menu(
    buttons: Query<(Entity, &PauseButton)>,
    over: OverPause,
    mut focus: ResMut<InputFocus>,
) {
    if focus.get().is_some() || !over.is_empty() {
        return;
    }
    let back = buttons
        .iter()
        .find(|(_, action)| **action == PauseButton::BackToGame);
    if let Some((back, _)) = back {
        focus.set(back, FocusCause::Navigated);
    }
}

/// Writes the state of the save of the world in the pause menu: being saved, failed, or how
/// long ago it was saved, from what `watch_autosaves` saw. A world whose saves are not counted
/// shows no state.
fn show_save_state(
    watch: Option<Res<AutosaveWatch>>,
    save_now: Option<Res<SaveNow>>,
    leaving: Option<Res<Leaving>>,
    mut lines: Query<(&mut Text, &mut TextColor), With<SaveStateLine>>,
    mut dots: Query<&mut BackgroundColor, With<SaveStateDot>>,
) {
    let state = watch.map(|watch| {
        save_state(
            save_now.is_some() || leaving.is_some(),
            watch.failing,
            watch.last_saved.map(|saved| saved.elapsed()),
        )
    });
    let (text, color) = state.map_or((String::new(), Color::NONE), |state| {
        (state.text(), state.color())
    });
    for (mut line, mut line_color) in &mut lines {
        if line.0 != text {
            line.0.clone_from(&text);
        }
        if state.is_some() {
            line_color.set_if_neq(TextColor(color));
        }
    }
    for mut dot in &mut dots {
        dot.set_if_neq(BackgroundColor(color));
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
    (origin, bench): (
        Option<Res<SessionOrigin>>,
        Option<Res<crate::bench::BenchSession>>,
    ),
    saves: Option<Res<LocalSaves>>,
    mut client: ResMut<RenetClient>,
    mut game: ResMut<NextState<GameState>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Ok(action) = buttons.get(event.entity) else {
        return;
    };
    match action {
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
        PauseButton::Journal => {
            commands.queue(OpenJournal {
                tab: None,
                opener: Some(event.entity),
            });
        }
        PauseButton::Settings => {
            if settings.is_empty() {
                let opener = Some(event.entity);
                spawn_settings(&mut commands, &assets, SettingsContext::Game, opener);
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
            autosaves.failing = true;
            autosaves.failed = saves.0.failures();
        }
        (tr(SAVE_FAILED), ToastKind::Error)
    };
    show_toast(&mut commands, text, kind, load_font(&assets));
    commands.remove_resource::<SaveNow>();
}

/// While the game is left for the title, the pause menu waits: every button is disabled, the
/// Friends and Claude ones too, the leaving one reads "Saving...", and its hints, which no key follows any
/// more, are hidden.
fn show_leaving(
    buttons: Query<(Entity, &PauseButton), Without<InteractionDisabled>>,
    corner: Query<
        Entity,
        (
            Or<(With<FriendsButton>, With<ClaudeButton>)>,
            Without<InteractionDisabled>,
        ),
    >,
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
    if !menus.is_empty() {
        for button in &corner {
            commands.entity(button).insert(InteractionDisabled);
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
        last_saved: None,
        failing: false,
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
        watch.last_saved = Some(Instant::now());
        watch.failing = false;
    }
    if failed > watch.failed {
        watch.failing = true;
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
    use shared::messages::WaitingRoomView;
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
            .add_message::<PauseAsked>()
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

    /// The label of the button `action` of the pause menu, and whether it is disabled.
    #[track_caller]
    fn pause_button(app: &mut App, action: PauseButton) -> (String, bool) {
        let world = app.world_mut();
        world
            .query::<(&PauseButton, &AccessibleLabel, Has<InteractionDisabled>)>()
            .iter(world)
            .find(|(button, ..)| **button == action)
            .map(|(_, label, disabled)| (label.0.to_string(), disabled))
            .unwrap_or_else(|| panic!("the pause menu has no {action:?}"))
    }

    /// The buttons of the pause menu.
    fn pause_actions(app: &mut App) -> Vec<PauseButton> {
        let world = app.world_mut();
        world.query::<&PauseButton>().iter(world).copied().collect()
    }

    fn a_world() -> SessionOrigin {
        SessionOrigin::World {
            name: "Survie".to_string(),
        }
    }

    fn a_server() -> SessionOrigin {
        SessionOrigin::Server {
            name: "Local".to_string(),
            ip: "127.0.0.1".to_string(),
            address: "127.0.0.1:8000".parse().unwrap(),
            realm: None,
            network: None,
        }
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
        assert_eq!(
            pause_button(&mut app, PauseButton::Ready),
            (tr("waiting_room.ready").to_string(), false)
        );
        assert!(!pause_button(&mut app, PauseButton::BackToLobby).1);
        // the vote changes the label; the start of the round disables both
        app.insert_resource(room(true));
        app.update();
        app.update();
        assert_eq!(
            pause_button(&mut app, PauseButton::Ready).0,
            tr("waiting_room.unready")
        );
        app.insert_resource(WaitingRoom(None));
        app.update();
        app.update();
        assert!(pause_button(&mut app, PauseButton::Ready).1);
        assert!(pause_button(&mut app, PauseButton::BackToLobby).1);
        assert!(!pause_button(&mut app, PauseButton::BackToGame).1);
    }

    /// Outside a waiting room, the menu has none of its buttons.
    #[test]
    fn outside_a_waiting_room_the_pause_menu_has_no_ready() {
        let mut app = app(UIMode::Closed);
        open_pause_menu(&mut app);
        let actions = pause_actions(&mut app);
        assert!(!actions.contains(&PauseButton::Ready), "{actions:?}");
        assert!(!actions.contains(&PauseButton::BackToLobby), "{actions:?}");
    }

    /// A world is saved and left, a server is disconnected from and never saved; each menu
    /// opens on Back to game and ends on its one way out.
    #[test]
    fn a_world_and_a_server_offer_their_own_way_out() {
        use PauseButton::*;
        let (world, server) = (a_world(), a_server());
        let lists = [
            (pause_buttons(Some(&world)), SaveAndQuit),
            (pause_buttons(None), SaveAndQuit),
            (pause_buttons(Some(&server)), Disconnect),
            (&BENCH_PAUSE_BUTTONS[..], BenchLeave),
        ];
        for (list, way_out) in lists {
            assert_eq!(list.first(), Some(&BackToGame), "{list:?}");
            assert_eq!(list.last(), Some(&way_out), "{list:?}");
            let leaving: Vec<_> = list.iter().filter(|action| action.leaves()).collect();
            assert_eq!(leaving, [&way_out], "{list:?}");
            // what the buttons taken away opened is behind these two
            assert!(list.contains(&Journal) && list.contains(&Settings));
        }
        assert!(offers_saving(Some(&world), false));
        assert!(offers_saving(None, false));
        assert!(!offers_saving(Some(&server), false));
        assert!(!offers_saving(Some(&world), true));
    }

    /// The menu of a server has no "Save now" and no state of a save; a world's has both.
    #[test]
    fn only_the_menu_of_a_world_shows_the_save() {
        for (origin, saves) in [(a_world(), true), (a_server(), false)] {
            let mut app = app(UIMode::Closed);
            app.insert_resource(origin);
            open_pause_menu(&mut app);
            let actions = pause_actions(&mut app);
            assert_eq!(actions.contains(&PauseButton::SaveNow), saves);
            let world = app.world_mut();
            let lines = world.query::<&SaveStateLine>().iter(world).count();
            assert_eq!(lines == 1, saves);
        }
    }

    /// The name of the session is the title of the menu, which keeps its own name for a screen
    /// reader.
    #[test]
    fn the_menu_is_titled_after_the_session() {
        let mut app = app(UIMode::Closed);
        app.insert_resource(a_world());
        open_pause_menu(&mut app);
        let world = app.world_mut();
        let texts: Vec<String> = world
            .query::<&Text>()
            .iter(world)
            .map(|text| text.0.clone())
            .collect();
        assert!(texts.contains(&a_world().name().to_string()), "{texts:?}");
        let label = world
            .query_filtered::<&AccessibleLabel, With<PauseMenu>>()
            .single(world)
            .unwrap();
        assert_eq!(label.0, tr(PAUSE_TITLE));
    }

    #[test]
    fn the_subtitle_says_only_what_is_known() {
        let (world, server) = (a_world(), a_server());
        let mode = tr("worlds.mode.creative");
        let full = pause_subtitle(Some(&world), Some(GameMode::Creative), Some(3), None);
        assert!(full.starts_with(mode), "{full}");
        assert!(full.contains('3'), "{full}");
        // a part that is not known leaves no separator behind
        assert_eq!(
            pause_subtitle(Some(&world), Some(GameMode::Creative), None, None),
            mode
        );
        assert_eq!(pause_subtitle(Some(&world), None, None, None), "");
        // a server shows neither the mode nor the day, a world no round trip
        let plain = pause_subtitle(Some(&server), Some(GameMode::Creative), Some(3), None);
        assert_eq!(plain, tr("pause.server"));
        let timed = pause_subtitle(Some(&server), None, None, Some(18));
        assert!(timed.starts_with(&plain) && timed.contains("18"), "{timed}");
        assert_eq!(pause_subtitle(Some(&world), None, None, Some(18)), "");
        assert_eq!(pause_subtitle(None, None, Some(3), Some(18)), "");
    }

    #[test]
    fn the_hints_show_the_keys_the_player_has() {
        let keys = |hints: Vec<(&str, &str)>| -> Vec<String> {
            hints.iter().map(|(key, _)| key.to_string()).collect()
        };
        assert_eq!(
            keys(pause_hints(Some("J"), Some("F2"), None)),
            ["Esc", "J", "F2"]
        );
        // an action without a key has no hint
        assert_eq!(keys(pause_hints(None, Some("F2"), None)), ["Esc", "F2"]);
        assert_eq!(keys(pause_hints(None, None, None)), ["Esc"]);
    }

    #[test]
    fn the_state_of_the_save_is_the_latest_news_of_it() {
        let s = Duration::from_secs;
        assert_eq!(save_state(false, false, None), SaveState::NotYet);
        assert_eq!(save_state(false, false, Some(s(3))), SaveState::Saved(s(3)));
        // a failure since the last save written hides how old that one is
        assert_eq!(save_state(false, true, Some(s(3))), SaveState::Failed);
        assert_eq!(save_state(true, true, Some(s(3))), SaveState::Saving);
        // every state has its own line, and an older save reads differently
        let lines = [
            SaveState::NotYet,
            SaveState::Saving,
            SaveState::Failed,
            SaveState::Saved(s(0)),
            SaveState::Saved(s(30)),
            SaveState::Saved(s(300)),
            SaveState::Saved(s(30_000)),
        ]
        .map(SaveState::text);
        for (at, line) in lines.iter().enumerate() {
            assert!(!line.is_empty());
            assert!(!lines[..at].contains(line), "{lines:?}");
        }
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
        let start = web_time::Instant::now();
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

        assert_eq!(
            save_now(&mut app),
            (tr("pause.save_now").to_string(), false)
        );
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

    /// The line of the state of the save.
    fn save_line(app: &mut App) -> String {
        let world = app.world_mut();
        let mut line = world.query_filtered::<&Text, With<SaveStateLine>>();
        line.single(world).unwrap().0.clone()
    }

    #[test]
    fn the_line_of_the_save_follows_the_saves() {
        let saves = SaveCounter::default();
        let mut app = saving_app(&saves);
        open_pause_menu(&mut app);
        app.update();
        assert_eq!(save_line(&mut app), SaveState::Saving.text());

        saves.bump();
        app.update();
        app.update();
        assert_eq!(save_line(&mut app), SaveState::Saved(Duration::ZERO).text());

        saves.bump_failure();
        app.update();
        app.update();
        assert_eq!(save_line(&mut app), SaveState::Failed.text());

        saves.bump();
        app.update();
        app.update();
        assert_eq!(save_line(&mut app), SaveState::Saved(Duration::ZERO).text());
    }

    /// A menu opened before any save says so rather than a made-up time.
    #[test]
    fn a_world_not_saved_yet_says_so() {
        let mut app = saving_app(&SaveCounter::default());
        app.world_mut().remove_resource::<SaveNow>();
        open_pause_menu(&mut app);
        app.update();
        assert_eq!(save_line(&mut app), SaveState::NotYet.text());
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

    /// In a page, the browser takes Escape to release the pointer lock and says the lock is lost:
    /// the game pauses as it would on Escape, and a lock lost again does not close the menu.
    #[test]
    fn a_pause_asked_opens_the_pause_menu_and_never_closes_it() {
        let mut app = app(UIMode::Closed);
        app.world_mut().write_message(PauseAsked);
        app.update();
        assert_eq!(menus(&mut app), 1);

        *app.world_mut().resource_mut::<UIMode>() = UIMode::Opened;
        app.world_mut().write_message(PauseAsked);
        app.update();
        assert_eq!(menus(&mut app), 1);
    }

    #[test]
    fn a_pause_asked_leaves_the_inventory_open() {
        let mut app = app(UIMode::Opened);
        app.world_mut().write_message(PauseAsked);
        app.update();
        assert_eq!(menus(&mut app), 0);
        assert_eq!(inventory(&mut app), Visibility::Visible);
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
