//! The Journal: what the player knows of the world, in one screen over the game. Its tabs are the
//! progress (`progress.rs`), the Codex (`ui/hud/codex`), the world map (`ui/hud/minimap`) and the
//! rules of the world (`rules.rs`): each of them draws its own content in the frame of the Journal.
//!
//! Its key (`GameAction::OpenCodex`, F1) opens it during gameplay on the tab seen last, and closes
//! it; the key of the map opens it on the map. Escape closes it, back to where it was opened from:
//! the game, or the pause menu, whose button gets the focus back. Anything else opens it with
//! `OpenJournal`.

use accesskit::{NodeId, Role};
use bevy::{
    a11y::AccessibilityNode,
    ecs::entity::Entities,
    input_focus::{tab_navigation::TabGroup, AutoFocus, FocusCause, InputFocus, InputFocusVisible},
    prelude::*,
    ui_widgets::{observe, Activate, ValueChange},
};

use crate::i18n::tr;
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::codex::{spawn_codex, CodexState, CODEX_TITLE};
use crate::ui::hud::minimap::world_map::{
    spawn_world_map, WorldMap, WORLD_MAP_HINTS, WORLD_MAP_TITLE,
};
use crate::ui::hud::{InventoryRoot, UIMode, UiDialog};
use crate::ui::menus::modal_open;
use crate::ui::menus::pause::PauseMenu;
use crate::ui::menus::progress::{spawn_progress, PROGRESS_TITLE};
use crate::ui::menus::rules::{spawn_world_rules, RulesOfTheWorld};
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::focus::keep_focus_inside;
use crate::ui::widgets::hints::{hint_bar, Hint, HintBar, HINT_BAR_HEIGHT};
use crate::ui::widgets::raised_bevel;
use crate::ui::widgets::tabs::{spawn_tabs, TabButton, TabChange, Tabs};

/// The title of the Journal.
pub const JOURNAL_TITLE: &str = "journal.title";

/// The panel of the Journal: as wide as the Codex needs, on the windows that have the room.
const PANEL_WIDTH: f32 = 1160.0;
const PANEL_HEIGHT: f32 = 760.0;

const PROGRESS_HINTS: [Hint; 4] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "←→",
        action: "Tabs",
    },
    Hint {
        keys: "↑↓",
        action: "Scroll",
    },
    Hint {
        keys: "Esc",
        action: "Back",
    },
];

const CODEX_HINTS: [Hint; 5] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "↑↓",
        action: "Choose",
    },
    Hint {
        keys: "Click",
        action: "Follow a link",
    },
    Hint {
        keys: "Bksp",
        action: "Back",
    },
    Hint {
        keys: "Esc",
        action: "Close",
    },
];

const RULES_HINTS: [Hint; 3] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "←→",
        action: "Change",
    },
    Hint {
        keys: "Esc",
        action: "Back",
    },
];

/// A tab of the Journal.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum JournalTab {
    Progress,
    #[default]
    Codex,
    Map,
    Rules,
}

impl JournalTab {
    /// The tabs, in the order of the bar.
    pub const ALL: [JournalTab; 4] = [
        JournalTab::Progress,
        JournalTab::Codex,
        JournalTab::Map,
        JournalTab::Rules,
    ];

    /// The key of its label in the language files.
    pub fn key(self) -> &'static str {
        match self {
            JournalTab::Progress => PROGRESS_TITLE,
            JournalTab::Codex => CODEX_TITLE,
            JournalTab::Map => WORLD_MAP_TITLE,
            JournalTab::Rules => "rules.title",
        }
    }

    pub fn label(self) -> &'static str {
        tr(self.key())
    }

    /// Its place in the bar.
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&tab| tab == self).unwrap_or(0)
    }

    fn hints(self) -> &'static [Hint] {
        match self {
            JournalTab::Progress => &PROGRESS_HINTS,
            JournalTab::Codex => &CODEX_HINTS,
            JournalTab::Map => &WORLD_MAP_HINTS,
            JournalTab::Rules => &RULES_HINTS,
        }
    }
}

/// The tab of the Journal seen last, which its key opens it on again: kept for the session.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct JournalState {
    pub tab: JournalTab,
}

/// The root of the Journal, spawned when it opens and despawned when it closes.
#[derive(Component)]
pub struct JournalRoot {
    /// What gets the focus back once it closes: the button that opened it.
    opener: Option<Entity>,
}

/// The tab bar of the Journal.
#[derive(Component)]
pub struct JournalTabs;

/// Where the content of the tab shown is drawn, spawned again when the player chooses another.
#[derive(Component, Default)]
pub struct JournalBody {
    /// The tab it shows.
    pub shown: Option<JournalTab>,
    /// What the tab shown would rather give the focus to when the Journal opens on it: the search
    /// of the Codex.
    focus: Option<Entity>,
}

/// A request to close the Journal, on its root, applied in `PostUpdate`: the key or the click
/// that asked for it must not also act on the screen beneath.
#[derive(Component)]
pub struct CloseJournal;

/// Opens the Journal on `tab`, or on the tab seen last; open already, it shows `tab`. Closed, it
/// gives the focus back to `opener`, the button that opened it. The inventory closes under it.
pub struct OpenJournal {
    pub tab: Option<JournalTab>,
    pub opener: Option<Entity>,
}

impl OpenJournal {
    /// Opens the Journal on `tab`, from no button.
    pub fn on(tab: JournalTab) -> Self {
        OpenJournal {
            tab: Some(tab),
            opener: None,
        }
    }
}

impl Command for OpenJournal {
    type Out = ();

    fn apply(self, world: &mut World) {
        let tab = self.tab.unwrap_or(world.resource::<JournalState>().tab);
        let mut bars = world.query_filtered::<(Entity, &Children), With<JournalTabs>>();
        if let Some((bar, children)) = bars.iter(world).next() {
            // open already: as if the player had chosen the tab
            let chosen = children.iter().find(|&child| {
                world
                    .get::<TabButton>(child)
                    .is_some_and(|button| button.0 == tab.index())
            });
            if let Some(value) = chosen {
                world.trigger(ValueChange {
                    source: bar,
                    value,
                    is_final: true,
                });
                world.flush();
            }
            return;
        }
        let mut inventories = world.query_filtered::<&mut Visibility, With<InventoryRoot>>();
        for mut visibility in inventories.iter_mut(world) {
            *visibility = Visibility::Hidden;
        }
        // over the pause menu, whatever had the focus there gets it back
        let mut pause = world.query_filtered::<(), With<PauseMenu>>();
        let paused = pause.iter(world).next().is_some();
        let opener = self.opener.or_else(|| {
            let focused = world.resource::<InputFocus>().get();
            focused.filter(|_| paused)
        });
        let assets = world.resource::<AssetServer>().clone();
        let bar = spawn_journal(&mut world.commands(), &assets, tab, opener);
        world.flush();
        // the tab shows, with its key hints, as if the player had chosen it
        world.trigger(TabChange {
            entity: bar,
            index: tab.index(),
        });
        world.flush();
        let mut bodies = world.query::<&JournalBody>();
        let wanted = bodies.iter(world).next().and_then(|body| body.focus);
        world
            .resource_mut::<InputFocus>()
            .set(wanted.unwrap_or(bar), FocusCause::Navigated);
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<JournalState>()
        .add_systems(
            Update,
            journal_keys
                .after(GameSet::UiMode)
                .run_if(in_state(GameState::Game))
                // the editor of a marker of the map takes Escape for itself
                .run_if(not(modal_open)),
        )
        .add_systems(PostUpdate, close_journal);
}

/// Spawns the frame of the Journal, its bar on `tab`, and returns the bar. The content of the tab
/// comes with the `TabChange` its caller triggers on it.
fn spawn_journal(
    commands: &mut Commands,
    assets: &AssetServer,
    tab: JournalTab,
    opener: Option<Entity>,
) -> Entity {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            JournalRoot { opener },
            Name::new("Journal"),
            UiDialog,
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(tr(JOURNAL_TITLE)),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect {
                    top: px(theme::space_l()),
                    bottom: px(HINT_BAR_HEIGHT + theme::space_l()),
                    left: px(theme::space_l()),
                    right: px(theme::space_l()),
                },
                ..default()
            },
            BackgroundColor(theme::bevel_lo().with_alpha(0.75)),
            Visibility::Visible,
            // over the pause menu (5)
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
    commands.spawn((
        Text::new(tr(JOURNAL_TITLE)),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_xl()).into(),
            ..default()
        },
        TextColor(theme::text()),
        Pickable::IGNORE,
        ChildOf(panel),
    ));
    let labels = JournalTab::ALL.map(JournalTab::label);
    let tabs = Tabs {
        label: tr(JOURNAL_TITLE),
        tabs: &labels,
        selected: tab.index(),
    };
    let bar = spawn_tabs(commands, &tabs, font.clone());
    commands
        .entity(bar)
        .insert((JournalTabs, AutoFocus, ChildOf(panel)))
        .observe(show_journal_tab);
    commands.spawn((
        JournalBody::default(),
        AccessibilityNode(accesskit::Node::new(Role::TabPanel)),
        Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            min_height: px(0),
            ..default()
        },
        ChildOf(panel),
    ));
    commands.spawn((
        Node::default(),
        ChildOf(panel),
        children![(
            button(tr("common.back"), ButtonVariant::Default, font),
            observe(move |_: On<Activate>, mut commands: Commands| {
                commands.entity(root).insert(CloseJournal);
            }),
        )],
    ));
    keep_focus_inside(commands, root, Some(bar));
    bar
}

/// Replaces the content of the Journal by that of the chosen tab, which labels it, and the key
/// hints by those of the tab. The tab is the one the key of the Journal opens it on next.
#[allow(clippy::too_many_arguments)]
fn show_journal_tab(
    change: On<TabChange>,
    body: Single<(Entity, &mut JournalBody, &mut AccessibilityNode)>,
    root: Single<Entity, With<JournalRoot>>,
    tabs: Query<(Entity, &TabButton, &ChildOf)>,
    hint_bars: Query<(Entity, &ChildOf), With<HintBar>>,
    mut state: ResMut<JournalState>,
    codex: Res<CodexState>,
    mut map: Option<ResMut<WorldMap>>,
    rules: RulesOfTheWorld,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Some(&tab) = JournalTab::ALL.get(change.index) else {
        return;
    };
    let (panel, mut body, mut node) = body.into_inner();
    if body.shown == Some(tab) {
        return;
    }
    body.shown = Some(tab);
    state.tab = tab;
    node.set_label(tab.label());
    if let Some((button, ..)) = tabs.iter().find(|(_, button, child_of)| {
        button.0 == change.index && child_of.parent() == change.entity
    }) {
        node.set_labelled_by(vec![NodeId(button.to_bits())]);
    }
    commands.entity(panel).despawn_related::<Children>();
    for (bar, child_of) in &hint_bars {
        if child_of.parent() == *root {
            commands.entity(bar).despawn();
        }
    }
    let font: Handle<Font> = assets.load(FONT_PATH);
    commands.spawn((
        hint_bar(tab.hints(), font.clone(), assets.load(MONO_FONT_PATH)),
        ChildOf(*root),
    ));
    body.focus = match tab {
        JournalTab::Progress => {
            spawn_progress(&mut commands, &assets, panel);
            None
        }
        JournalTab::Codex => Some(spawn_codex(&mut commands, &assets, &codex, panel)),
        JournalTab::Map => {
            if let Some(map) = map.as_deref_mut() {
                // centred on the player each time it shows
                map.focus = None;
                spawn_world_map(&mut commands, &assets, map, panel);
            }
            None
        }
        JournalTab::Rules => {
            spawn_world_rules(&mut commands, rules.editor_spec(), font, panel);
            None
        }
    };
}

/// Whether one of the keys of `action` just pressed is a function key, which writes nothing in a
/// text field: it acts even while the player types in the search of the Codex.
fn function_key_pressed(action: GameAction, keys: &ButtonInput<KeyCode>, key_map: &KeyMap) -> bool {
    const FUNCTION_KEYS: [KeyCode; 12] = [
        KeyCode::F1,
        KeyCode::F2,
        KeyCode::F3,
        KeyCode::F4,
        KeyCode::F5,
        KeyCode::F6,
        KeyCode::F7,
        KeyCode::F8,
        KeyCode::F9,
        KeyCode::F10,
        KeyCode::F11,
        KeyCode::F12,
    ];
    key_map.map.get(&action).is_some_and(|bound| {
        bound
            .iter()
            .any(|key| FUNCTION_KEYS.contains(key) && keys.just_pressed(*key))
    })
}

/// The key of the Journal opens it during gameplay, with the inventory open or over the pause
/// menu, on the tab seen last, and closes it, as Escape does; the key of the map opens it on the
/// map during gameplay, shows the map in the Journal open on another tab, and closes it from the
/// map. A key that writes a letter is the search's while the player types in it.
#[allow(clippy::type_complexity)]
fn journal_keys(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    state: Res<JournalState>,
    roots: Query<Entity, With<JournalRoot>>,
    others: Query<&Visibility, (With<UiDialog>, Without<PauseMenu>, Without<InventoryRoot>)>,
    mut commands: Commands,
) {
    let typing = *ui_mode == UIMode::Typing;
    let journal = is_action_just_pressed(GameAction::OpenCodex, &keys, &key_map);
    let map = !typing && is_action_just_pressed(GameAction::OpenMap, &keys, &key_map);
    if let Ok(root) = roots.single() {
        let journal =
            journal && (!typing || function_key_pressed(GameAction::OpenCodex, &keys, &key_map));
        let escape = is_action_just_pressed(GameAction::Escape, &keys, &key_map);
        if escape || journal || (map && state.tab == JournalTab::Map) {
            commands.entity(root).insert(CloseJournal);
        } else if map {
            commands.queue(OpenJournal::on(JournalTab::Map));
        }
        return;
    }
    // not over a chest, the settings or any other screen open over the game
    if typing || others.iter().any(|shown| *shown != Visibility::Hidden) {
        return;
    }
    if journal {
        commands.queue(OpenJournal {
            tab: None,
            opener: None,
        });
    } else if map && *ui_mode == UIMode::Closed {
        commands.queue(OpenJournal::on(JournalTab::Map));
    }
}

/// Closes the Journal asked to close, the focus back on the button that opened it, with its ring
/// when a key closed it; opened from the game, nothing has the focus.
fn close_journal(
    roots: Query<(Entity, &JournalRoot), With<CloseJournal>>,
    entities: &Entities,
    keys: Res<ButtonInput<KeyCode>>,
    mut focus: ResMut<InputFocus>,
    mut visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    for (root, journal) in &roots {
        commands.entity(root).despawn();
        match journal.opener.filter(|&opener| entities.contains(opener)) {
            Some(opener) => {
                focus.set(opener, FocusCause::Navigated);
                visible.0 |= keys.get_just_pressed().next().is_some();
            }
            None => focus.clear(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_has_its_place_in_the_bar() {
        for (index, tab) in JournalTab::ALL.into_iter().enumerate() {
            assert_eq!(tab.index(), index);
        }
    }

    #[test]
    fn a_function_key_acts_while_typing_and_a_letter_does_not() {
        let mut key_map = KeyMap {
            map: std::collections::BTreeMap::new(),
        };
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::F1);
        keys.press(KeyCode::KeyJ);
        key_map.map.insert(GameAction::OpenCodex, vec![KeyCode::F1]);
        assert!(function_key_pressed(GameAction::OpenCodex, &keys, &key_map));
        key_map
            .map
            .insert(GameAction::OpenCodex, vec![KeyCode::KeyJ]);
        assert!(!function_key_pressed(
            GameAction::OpenCodex,
            &keys,
            &key_map
        ));
    }
}
