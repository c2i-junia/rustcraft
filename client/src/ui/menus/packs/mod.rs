//! The Content & Mods screen (`MenuState::Packs`). From the main menu it lists the official
//! modules, the packs and the experiences installed (`PacksScreenContext::Global`); from the
//! Configure button of the Singleplayer screen it edits the modules, the packs and the rules of
//! a world, and saves them in its `world.ron` (`PacksScreenContext::ExistingWorld`).

pub mod browser;
pub mod catalog;

use std::path::PathBuf;
use std::sync::Arc;

use bevy::{
    input_focus::tab_navigation::TabGroup,
    prelude::*,
    ui_widgets::{observe, Activate},
};
use shared::{ActiveFeatures, GameFolderPaths, WorldManifest};

use super::background::menu_background;
use super::rules::{spawn_rules_editor, RuleEdited, RulesEditor, RulesEditorSpec};
use super::worlds::{backup_world, save_world_manifest};
use super::{modal_open, text, MenuState};
use crate::i18n::tr;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::hints::HINT_BAR_HEIGHT;
use crate::ui::widgets::list::{spawn_list_card, spawn_scroll_list, WheelStep};
use crate::ui::widgets::tabs::{spawn_tabs, TabChange, Tabs};
use crate::ui::widgets::text_field::text_field_focused;
use crate::ui::widgets::toast::{show_toast, ToastKind};
use browser::{spawn_pack_browser, LeaveScreen, PackBrowser, PacksEdited};
use catalog::Catalog;

/// What the Content & Mods screen shows, set before it opens.
#[derive(Resource, Clone, Debug, Default)]
pub enum PacksScreenContext {
    /// The packs and the experiences installed, from the main menu.
    #[default]
    Global,
    /// The modules, the packs and the rules of a saved world, from the Singleplayer screen.
    ExistingWorld {
        /// The folder of the world.
        world_path: PathBuf,
        world_name: String,
        /// Its manifest as saved.
        manifest: WorldManifest,
    },
}

/// The root of the Content & Mods screen, and what it edits.
#[derive(Component)]
struct PacksScreen {
    /// The browser of the packs, which holds the manifest edited.
    browser: Entity,
    /// The rules editor of a world.
    editor: Option<Entity>,
}

pub(super) fn plugin(app: &mut App) {
    browser::plugin(app);
    app.add_systems(OnEnter(MenuState::Packs), packs_setup)
        .add_observer(leave_from_the_search)
        .add_systems(
            Update,
            leave_on_escape
                .run_if(in_state(MenuState::Packs))
                .run_if(not(modal_open))
                .run_if(not(text_field_focused)),
        );
}

/// Spawns the tab bar `tabs` and the pages it switches between, one per tab, the first shown,
/// under `parent`; returns the pages, in which the caller spawns their content.
pub(crate) fn spawn_tab_pages(
    commands: &mut Commands,
    parent: Entity,
    tabs: &Tabs,
    font: &Handle<Font>,
) -> Vec<Entity> {
    let bar = spawn_tabs(commands, tabs, font.clone());
    commands.entity(bar).insert(ChildOf(parent));
    let pages: Vec<Entity> = (0..tabs.tabs.len())
        .map(|index| {
            commands
                .spawn((
                    Node {
                        display: if index == tabs.selected {
                            Display::Flex
                        } else {
                            Display::None
                        },
                        flex_direction: FlexDirection::Column,
                        flex_grow: 1.0,
                        min_height: px(0),
                        row_gap: px(theme::space_m()),
                        ..default()
                    },
                    ChildOf(parent),
                ))
                .id()
        })
        .collect();
    let shown = pages.clone();
    commands
        .entity(bar)
        .observe(move |change: On<TabChange>, mut nodes: Query<&mut Node>| {
            for (index, &page) in shown.iter().enumerate() {
                if let Ok(mut node) = nodes.get_mut(page) {
                    node.display = if index == change.index {
                        Display::Flex
                    } else {
                        Display::None
                    };
                }
            }
        });
    pages
}

/// Spawns the screen for its context.
fn packs_setup(
    context: Option<Res<PacksScreenContext>>,
    paths: Res<GameFolderPaths>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let context = context.as_deref().cloned().unwrap_or_default();
    let font: Handle<Font> = assets.load(FONT_PATH);
    let catalog = Arc::new(Catalog::load(&paths.assets_folder_path));
    let root = commands
        .spawn((
            menu_background(&assets),
            DespawnOnExit(MenuState::Packs),
            TabGroup::new(0),
        ))
        .id();
    let content = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                padding: UiRect {
                    left: px(theme::space_xl()),
                    right: px(theme::space_xl()),
                    top: px(theme::space_xl()),
                    bottom: px(HINT_BAR_HEIGHT + theme::space_xl()),
                },
                row_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    let header = commands
        .spawn((
            Node {
                align_items: AlignItems::Baseline,
                column_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    commands.spawn((
        text(tr("packs.title"), theme::font_xl(), theme::text(), &font),
        ChildOf(header),
    ));
    let (tabs, world) = match &context {
        PacksScreenContext::Global => ([tr("packs.tab.packs"), tr("packs.tab.experiences")], None),
        PacksScreenContext::ExistingWorld {
            world_name,
            manifest,
            ..
        } => (
            [tr("packs.tab.packs"), tr("new_world.tab.rules")],
            Some((world_name.clone(), manifest.clone())),
        ),
    };
    if let Some((name, _)) = &world {
        commands.spawn((
            text(name, theme::font_l(), theme::muted(), &font),
            ChildOf(header),
        ));
    }
    let pages = spawn_tab_pages(
        &mut commands,
        content,
        &Tabs {
            label: tr("packs.title"),
            tabs: &tabs,
            selected: 0,
        },
        &font,
    );
    let manifest = world.as_ref().map(|(_, manifest)| manifest.clone());
    let browser = spawn_pack_browser(
        &mut commands,
        Arc::clone(&catalog),
        manifest.clone(),
        font.clone(),
    );
    commands.entity(browser).insert(ChildOf(pages[0]));
    let editor = match manifest {
        Some(manifest) => {
            let features = ActiveFeatures::from_manifest(&manifest);
            let editor = spawn_rules_editor(
                &mut commands,
                RulesEditorSpec {
                    rules: manifest.rules,
                    preset: catalog.preset_rules(&features),
                    features,
                    editable: true,
                },
                font.clone(),
            );
            commands
                .entity(editor)
                .insert(ChildOf(pages[1]))
                .observe(keep_edited_rule);
            commands
                .entity(browser)
                .entry::<PackBrowser>()
                .and_modify(move |mut browser| browser.saved = Some(manifest));
            commands.entity(browser).observe(follow_edited_packs);
            Some(editor)
        }
        None => {
            spawn_experiences(&mut commands, pages[1], &catalog, &font);
            None
        }
    };
    commands
        .entity(root)
        .insert(PacksScreen { browser, editor });
    let footer = commands
        .spawn((
            Node {
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    commands.spawn((
        button(tr("common.back"), ButtonVariant::Default, font.clone()),
        ChildOf(footer),
        observe(
            |_: On<Activate>,
             context: Option<Res<PacksScreenContext>>,
             mut menu: ResMut<NextState<MenuState>>| {
                menu.set(back_to(context.as_deref()));
            },
        ),
    ));
    if world.is_some() {
        commands.spawn((
            button(tr("common.save"), ButtonVariant::Primary, font),
            ChildOf(footer),
            observe(save_the_world),
        ));
    }
}

/// The screen Back and Escape go to: the one the screen was opened from.
fn back_to(context: Option<&PacksScreenContext>) -> MenuState {
    match context {
        Some(PacksScreenContext::ExistingWorld { .. }) => MenuState::Solo,
        _ => MenuState::Main,
    }
}

/// Lists the experiences of `catalog` in `page`, each with what it brings.
fn spawn_experiences(
    commands: &mut Commands,
    page: Entity,
    catalog: &Catalog,
    font: &Handle<Font>,
) {
    let scroll = spawn_scroll_list(commands, WheelStep::Item);
    commands.entity(scroll.frame).insert(ChildOf(page));
    let lang = crate::i18n::language().code();
    for experience in &catalog.experiences {
        let name = experience.name.get(lang);
        let card = spawn_list_card(commands, scroll.list, name);
        let footprint = catalog.footprint(&catalog.manifest_of(experience));
        let includes = crate::i18n::trf(
            "new_world.experience.includes",
            &[("modules", &footprint.modules), ("rules", &footprint.rules)],
        );
        let impact = crate::i18n::trf(
            "new_world.experience.impact",
            &[("keys", &footprint.keys), ("gauges", &footprint.gauges)],
        );
        commands.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(0),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(card),
            children![
                text(name, theme::font_m(), theme::text(), font),
                text(
                    experience.summary.get(lang),
                    theme::font_s(),
                    theme::muted(),
                    font
                ),
                text(
                    &format!("{includes} · {impact}"),
                    theme::font_s(),
                    theme::muted(),
                    font
                ),
            ],
        ));
    }
}

/// Keeps a rule changed in the rules editor of a world in the manifest of its browser, which is
/// the one saved.
fn keep_edited_rule(
    edited: On<RuleEdited>,
    screens: Query<&PacksScreen>,
    mut browsers: Query<&mut PackBrowser>,
) {
    for screen in &screens {
        let Ok(mut browser) = browsers.get_mut(screen.browser) else {
            continue;
        };
        if let Some(manifest) = browser.manifest.as_mut() {
            if let Err(err) = manifest.rules.set_by_name(&edited.name, &edited.value) {
                warn!("{err}");
            }
        }
    }
}

/// Shows the rules of the modules turned on or off in the rules editor of the world, greyed out
/// or not, with the rules of the moves a module off turned off.
fn follow_edited_packs(
    edited: On<PacksEdited>,
    browsers: Query<&PackBrowser>,
    screens: Query<&PacksScreen>,
    mut editors: Query<&mut RulesEditor>,
) {
    let Some(manifest) = browsers
        .get(edited.entity)
        .ok()
        .and_then(|browser| browser.manifest.as_ref())
    else {
        return;
    };
    for screen in &screens {
        let Some(mut editor) = screen
            .editor
            .and_then(|editor| editors.get_mut(editor).ok())
        else {
            continue;
        };
        editor.rules = manifest.rules;
        editor.features = ActiveFeatures::from_manifest(manifest);
        editor.dirty = true;
    }
}

/// Saves the manifest edited in the `world.ron` of the world, after backing the world up when
/// the player asked to, then goes back to the Singleplayer screen. A failure stays on the screen
/// and says why.
fn save_the_world(
    _: On<Activate>,
    context: Option<Res<PacksScreenContext>>,
    screens: Query<&PacksScreen>,
    browsers: Query<&PackBrowser>,
    assets: Res<AssetServer>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Some(PacksScreenContext::ExistingWorld {
        world_path,
        world_name,
        ..
    }) = context.as_deref()
    else {
        return;
    };
    let Some(browser) = screens
        .single()
        .ok()
        .and_then(|screen| browsers.get(screen.browser).ok())
    else {
        return;
    };
    let Some(manifest) = browser.manifest.clone() else {
        return;
    };
    let backup = match (browser.backup, world_path.parent()) {
        (true, Some(saves)) => backup_world(saves, world_name).map(Some),
        _ => Ok(None),
    };
    let saved = backup.and_then(|copy| {
        if let Some(copy) = copy {
            info!("Backed the world {world_name:?} up as {copy:?}");
        }
        save_world_manifest(world_path, manifest)
    });
    match saved {
        Ok(()) => {
            info!("Saved the packs and the rules of the world {world_name:?}");
            menu.set(MenuState::Solo);
        }
        Err(err) => {
            error!("Could not save the packs of the world {world_name:?}: {err}");
            let message = match err.kind() {
                std::io::ErrorKind::StorageFull => tr("error.disk_full").to_string(),
                std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
                    tr("error.no_permission").to_string()
                }
                _ => err.to_string(),
            };
            show_toast(
                &mut commands,
                &message,
                ToastKind::Error,
                assets.load(FONT_PATH),
            );
        }
    }
}

/// Escape goes back where the screen was opened from.
fn leave_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    context: Option<Res<PacksScreenContext>>,
    mut menu: ResMut<NextState<MenuState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        menu.set(back_to(context.as_deref()));
    }
}

/// Escape in the search field of a browser leaves its screen: this one, or the New World screen.
fn leave_from_the_search(
    _: On<LeaveScreen>,
    state: Res<State<MenuState>>,
    context: Option<Res<PacksScreenContext>>,
    mut menu: ResMut<NextState<MenuState>>,
) {
    match state.get() {
        MenuState::Packs => menu.set(back_to(context.as_deref())),
        MenuState::NewWorld => menu.set(MenuState::Solo),
        _ => {}
    }
}
