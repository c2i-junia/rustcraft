//! The settings screen: one panel with a tab per kind of setting, Controls, Video, Audio,
//! Interface and HUD, and the About tab, which says the version and opens the credits. Every
//! change applies and is saved at once.

pub mod about;
pub mod audio;
pub mod controls;
pub mod hud;
pub mod interface;
pub mod video;

use crate::i18n::tr;
use accesskit::{NodeId, Role};
use bevy::{
    a11y::AccessibilityNode,
    ecs::entity::Entities,
    input_focus::{tab_navigation::TabGroup, AutoFocus, FocusCause, InputFocus, InputFocusVisible},
    prelude::*,
    text::{EditableText, TextEdit},
    ui_widgets::{observe, Activate, ValueChange},
};

use super::background::menu_background;
use super::MenuState;
use crate::audio::settings::AudioSettings;
use crate::camera::ViewSettings;
use crate::state::{GameState, KeyMap};
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::credits::scroll_credits;
use crate::ui::hud::UiDialog;
use crate::ui::menus::modal_open;
use crate::ui::settings::InterfaceSettings;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::hints::{hint_bar, Hint, HintBar, HINT_BAR_HEIGHT};
use crate::ui::widgets::tabs::{spawn_tabs, TabButton, TabChange, Tabs};
use crate::ui::widgets::text_field::text_field_focused;
use crate::world::{BiomeBlend, VideoCeiling};
use about::{spawn_about_tab, ABOUT_HINTS};
use audio::spawn_audio_tab;
use controls::{
    spawn_controls_tab, ControlsView, KeyCapture, KeySearch, KeySearchField, CONTROLS_HINTS,
};
use hud::spawn_hud_tab;
use interface::{show_scale_limit, spawn_interface_tab};
use video::{show_render_distance_note, show_target_fps_note, spawn_video_tab};

/// Where the settings are open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsContext {
    /// From the main menu, as the screen `MenuState::Settings`.
    Menu,
    /// From the pause menu, over the game, which goes on beneath them.
    Game,
}

/// The root of the settings.
#[derive(Component)]
pub struct SettingsRoot {
    pub context: SettingsContext,
    /// Where the focus goes back to when the settings close in game, if that still exists: the
    /// button that opened them.
    pub restore_focus: Option<Entity>,
}

/// The tabs of the settings, in the order of the tab bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SettingsTab {
    #[default]
    Controls,
    Video,
    Audio,
    Interface,
    Hud,
    /// The game, its version and its credits.
    About,
}

/// The tab the settings of the menus next open on, taken when they open: Controls without it.
#[derive(Resource, Clone, Copy, Debug)]
pub struct OpenSettingsOn(pub SettingsTab);

impl SettingsTab {
    pub const ALL: [SettingsTab; 6] = [
        SettingsTab::Controls,
        SettingsTab::Video,
        SettingsTab::Audio,
        SettingsTab::Interface,
        SettingsTab::Hud,
        SettingsTab::About,
    ];

    /// The place of the tab in the tab bar.
    pub fn index(self) -> usize {
        SettingsTab::ALL
            .iter()
            .position(|&tab| tab == self)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::Controls => tr("settings.controls"),
            SettingsTab::Video => tr("settings.video"),
            SettingsTab::Audio => tr("settings.audio"),
            SettingsTab::Interface => tr("settings.interface"),
            SettingsTab::Hud => tr("settings.tab.hud"),
            SettingsTab::About => tr("settings.tab.about"),
        }
    }
}

/// The content of the current tab, spawned again when the player chooses another tab.
#[derive(Component)]
pub struct SettingsPanel;

/// The right end of the footer of the settings, beside Back: the actions of the current tab.
#[derive(Component)]
pub struct FooterActions;

/// The tab bar of the settings.
#[derive(Component)]
struct SettingsTabs;

/// A request to close the settings, on their root, applied in `PostUpdate`: the key or the click
/// that asked for it must not also act on the screen beneath.
#[derive(Component)]
pub(crate) struct CloseSettings;

/// The key hints of the Video, Audio and Interface tabs, whose controls change with the arrows:
/// Enter does nothing there.
pub const SETTINGS_HINTS: [Hint; 3] = [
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

/// The width of the panel of the settings.
const PANEL_WIDTH: f32 = 720.0;
/// The height of the panel: the same for every tab, so that the tabs do not move.
const PANEL_HEIGHT: f32 = 620.0;

pub fn settings_plugin(app: &mut App) {
    controls::plugin(app);
    app.init_resource::<about::ThisRelease>()
        .add_systems(OnEnter(MenuState::Settings), open_menu_settings)
        .add_systems(
            Update,
            (
                settings_escape
                    // the Escape that skips the credits does not close the settings
                    .before(scroll_credits)
                    .run_if(settings_open)
                    .run_if(not(modal_open))
                    .run_if(not(text_field_focused)),
                focus_key_search
                    .run_if(settings_open)
                    .run_if(not(modal_open)),
                show_scale_limit.run_if(any_with_component::<interface::ScaleLimitNote>),
                show_render_distance_note.run_if(any_with_component::<video::RenderDistanceNote>),
                show_target_fps_note.run_if(any_with_component::<video::TargetFpsNote>),
                about::fill_release_notes.run_if(any_with_component::<about::ReleaseNotesHost>),
            ),
        )
        .add_systems(PostUpdate, close_settings);
}

/// Whether the settings are open.
pub fn settings_open(roots: Query<(), With<SettingsRoot>>) -> bool {
    !roots.is_empty()
}

fn open_menu_settings(
    tab: Option<Res<OpenSettingsOn>>,
    mut commands: Commands,
    assets: Res<AssetServer>,
) {
    let tab = tab.map_or(SettingsTab::default(), |tab| tab.0);
    commands.remove_resource::<OpenSettingsOn>();
    spawn_settings_on(
        &mut commands,
        &assets,
        SettingsContext::Menu,
        None,
        tab.index(),
    );
}

/// Spawns the settings, open on the Controls tab, and returns their root. Closed in game, they
/// give the focus back to `restore_focus`.
pub fn spawn_settings(
    commands: &mut Commands,
    assets: &AssetServer,
    context: SettingsContext,
    restore_focus: Option<Entity>,
) -> Entity {
    spawn_settings_on(commands, assets, context, restore_focus, 0)
}

/// Spawns the settings open on the tab `tab` of `SettingsTab::ALL`.
pub fn spawn_settings_on(
    commands: &mut Commands,
    assets: &AssetServer,
    context: SettingsContext,
    restore_focus: Option<Entity>,
    tab: usize,
) -> Entity {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = match context {
        SettingsContext::Menu => commands
            .spawn((
                menu_background(assets),
                DespawnOnExit(MenuState::Settings),
                TabGroup::new(0),
            ))
            .id(),
        // over the pause menu (5)
        SettingsContext::Game => commands
            .spawn((
                UiDialog,
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(theme::bevel_lo().with_alpha(0.7)),
                Visibility::Visible,
                GlobalZIndex(6),
                TabGroup::modal(),
                DespawnOnExit(GameState::Game),
            ))
            .id(),
    };
    commands.entity(root).insert(SettingsRoot {
        context,
        restore_focus,
    });
    commands.insert_resource(KeySearch::default());
    commands.insert_resource(ControlsView::default());
    // the panel in the middle of the space the key hints leave
    let content = commands
        .spawn((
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
            ChildOf(root),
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
            BorderColor {
                top: theme::bevel_hi(),
                left: theme::bevel_hi(),
                bottom: theme::bevel_lo(),
                right: theme::bevel_lo(),
            },
            ChildOf(content),
        ))
        .id();
    commands.spawn((
        Text::new(tr("settings.title")),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_xl()).into(),
            ..default()
        },
        TextColor(theme::text()),
        ChildOf(panel),
    ));
    let labels = SettingsTab::ALL.map(SettingsTab::label);
    let tabs = Tabs {
        label: tr("settings.title"),
        tabs: &labels,
        selected: tab,
    };
    let bar = spawn_tabs(commands, &tabs, font.clone());
    commands
        .entity(bar)
        .insert((SettingsTabs, AutoFocus, ChildOf(panel)))
        .observe(show_tab);
    commands.spawn((
        SettingsPanel,
        AccessibilityNode(accesskit::Node::new(Role::TabPanel)),
        Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            min_height: px(0),
            padding: UiRect::top(px(theme::space_l())),
            row_gap: px(theme::space_xl()),
            ..default()
        },
        ChildOf(panel),
    ));
    commands.spawn((
        Node {
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        ChildOf(panel),
        children![
            (
                button(tr("common.back"), ButtonVariant::Default, font.clone()),
                observe(move |_: On<Activate>, mut commands: Commands| {
                    commands.entity(root).insert(CloseSettings);
                }),
            ),
            (
                FooterActions,
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(theme::space_l()),
                    ..default()
                }
            ),
        ],
    ));
    // the first tab shows, with its key hints, as if the player had chosen it
    commands.trigger(TabChange {
        entity: bar,
        index: tab,
    });
    root
}

/// Replaces the content of the settings panel by the content of the chosen tab, which labels it,
/// the actions of the footer and the key hints by those of the tab.
#[allow(clippy::too_many_arguments)]
fn show_tab(
    change: On<TabChange>,
    panel: Single<(Entity, &mut AccessibilityNode), With<SettingsPanel>>,
    footer: Single<Entity, With<FooterActions>>,
    tabs: Query<(Entity, &TabButton, &ChildOf)>,
    root: Single<(Entity, &SettingsRoot)>,
    hint_bars: Query<(Entity, &ChildOf), With<HintBar>>,
    key_map: Res<KeyMap>,
    (search, controls_view): (Res<KeySearch>, Res<ControlsView>),
    audio: Res<AudioSettings>,
    interface: Res<InterfaceSettings>,
    features: Option<Res<shared::ActiveFeatures>>,
    video: (Res<VideoCeiling>, Res<BiomeBlend>, Res<ViewSettings>),
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let tab = SettingsTab::ALL[change.index];
    let (panel, mut node) = panel.into_inner();
    node.set_label(tab.label());
    if let Some((button, ..)) = tabs.iter().find(|(_, button, child_of)| {
        button.0 == change.index && child_of.parent() == change.entity
    }) {
        node.set_labelled_by(vec![NodeId(button.to_bits())]);
    }
    commands.entity(panel).despawn_related::<Children>();
    commands.entity(*footer).despawn_related::<Children>();
    let font: Handle<Font> = assets.load(FONT_PATH);
    let glyph_font: Handle<Font> = assets.load(MONO_FONT_PATH);
    let (root, context) = (root.0, root.1.context);
    for (bar, child_of) in &hint_bars {
        if child_of.parent() == root {
            commands.entity(bar).despawn();
        }
    }
    let hints: &[Hint] = match tab {
        SettingsTab::Controls => &CONTROLS_HINTS,
        SettingsTab::Video | SettingsTab::Audio | SettingsTab::Interface | SettingsTab::Hud => {
            &SETTINGS_HINTS
        }
        SettingsTab::About => &ABOUT_HINTS,
    };
    spawn_hints(&mut commands, root, hints, &assets);
    match tab {
        SettingsTab::Controls => spawn_controls_tab(
            &mut commands,
            (panel, *footer),
            (&key_map, &interface, &video.2),
            (&search, &controls_view, features.as_deref()),
            (font, glyph_font),
        ),
        SettingsTab::Video => {
            let (ceiling, biome_blend, view) = &video;
            spawn_video_tab(&mut commands, panel, (ceiling, biome_blend, view), font)
        }
        SettingsTab::Audio => spawn_audio_tab(&mut commands, panel, &audio, font),
        SettingsTab::Interface => spawn_interface_tab(&mut commands, panel, &interface, font),
        SettingsTab::Hud => spawn_hud_tab(
            &mut commands,
            (panel, *footer),
            &interface,
            features.as_deref(),
            font,
        ),
        SettingsTab::About => spawn_about_tab(&mut commands, panel, context, font),
    }
}

/// Spawns the key hints `hints` at the bottom of the settings `root`, and returns the bar.
fn spawn_hints(
    commands: &mut Commands,
    root: Entity,
    hints: &[Hint],
    assets: &AssetServer,
) -> Entity {
    let bar = hint_bar(hints, assets.load(FONT_PATH), assets.load(MONO_FONT_PATH));
    commands.spawn((bar, ChildOf(root))).id()
}

/// Escape closes the settings, unless a key slot is waiting for a key: Escape then cancels that.
fn settings_escape(
    keys: Res<ButtonInput<KeyCode>>,
    capture: Res<KeyCapture>,
    roots: Query<Entity, With<SettingsRoot>>,
    mut commands: Commands,
) {
    if !keys.just_pressed(KeyCode::Escape) || capture.is_active() {
        return;
    }
    for root in &roots {
        commands.entity(root).insert(CloseSettings);
    }
}

/// Ctrl+F gives the focus to the search of the Controls tab, its text selected, from any tab: from
/// another tab it first goes back to Controls, whose field takes the focus once it is spawned. A
/// slot waiting for a key takes Ctrl+F for itself.
#[allow(clippy::too_many_arguments)]
fn focus_key_search(
    keys: Res<ButtonInput<KeyCode>>,
    capture: Res<KeyCapture>,
    mut requested: Local<bool>,
    fields: Query<Entity, With<KeySearchField>>,
    bars: Query<(Entity, &Children), With<SettingsTabs>>,
    tabs: Query<&TabButton>,
    mut texts: Query<&mut EditableText>,
    mut focus: ResMut<InputFocus>,
    mut visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if ctrl && keys.just_pressed(KeyCode::KeyF) && !capture.is_active() {
        *requested = true;
        if fields.is_empty() {
            let controls = SettingsTab::ALL
                .iter()
                .position(|&tab| tab == SettingsTab::Controls);
            for (bar, children) in &bars {
                let tab = children
                    .iter()
                    .find(|&child| tabs.get(child).is_ok_and(|tab| Some(tab.0) == controls));
                if let Some(tab) = tab {
                    commands.trigger(ValueChange {
                        source: bar,
                        value: tab,
                        is_final: true,
                    });
                }
            }
        }
    }
    if !*requested {
        return;
    }
    if let Some(field) = fields.iter().next() {
        *requested = false;
        focus.set(field, FocusCause::Navigated);
        visible.0 = true;
        if let Ok(mut text) = texts.get_mut(field) {
            text.queue_edit(TextEdit::SelectAll);
        }
    }
}

/// Closes the settings asked to close: from the main menu, back to it; in game, back to the
/// pause menu, which stayed open beneath them, the focus on the button that opened them, with
/// its ring when a key closed them.
pub(crate) fn close_settings(
    roots: Query<(Entity, &SettingsRoot), With<CloseSettings>>,
    entities: &Entities,
    keys: Res<ButtonInput<KeyCode>>,
    mut menu_state: ResMut<NextState<MenuState>>,
    mut focus: ResMut<InputFocus>,
    mut visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    for (root, settings) in &roots {
        commands.entity(root).remove::<CloseSettings>();
        match settings.context {
            SettingsContext::Menu => menu_state.set(MenuState::Main),
            SettingsContext::Game => {
                commands.entity(root).despawn();
                match settings.restore_focus.filter(|&e| entities.contains(e)) {
                    Some(opener) => {
                        focus.set(opener, FocusCause::Navigated);
                        if keys.get_just_pressed().next().is_some() {
                            visible.0 = true;
                        }
                    }
                    None => focus.clear(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<MenuState>()
            .init_resource::<InputFocus>()
            .init_resource::<InputFocusVisible>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(PostUpdate, close_settings);
        app
    }

    #[test]
    fn closing_the_settings_in_game_gives_the_focus_back() {
        let mut app = app();
        let opener = app.world_mut().spawn_empty().id();
        let root = app
            .world_mut()
            .spawn((
                SettingsRoot {
                    context: SettingsContext::Game,
                    restore_focus: Some(opener),
                },
                CloseSettings,
            ))
            .id();
        app.update();
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(opener));
        assert!(app.world().get_entity(root).is_err());

        // the opener is gone: the focus goes nowhere
        app.world_mut().despawn(opener);
        let root = app
            .world_mut()
            .spawn((
                SettingsRoot {
                    context: SettingsContext::Game,
                    restore_focus: Some(opener),
                },
                CloseSettings,
            ))
            .id();
        app.update();
        assert_eq!(app.world().resource::<InputFocus>().get(), None);
        assert!(app.world().get_entity(root).is_err());
    }
}
