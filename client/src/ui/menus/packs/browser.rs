//! The browser of the packs (`PackBrowser`): the official modules and the packs as cards grouped
//! by kind, each with its badges and, for a world, the switch that turns it on or off, beside an
//! inspector of the selected one: what it adds, what it requires, works with and conflicts with,
//! and a button that turns on a requirement that is off.
//!
//! It edits a copy of a world's manifest (`PackBrowser::manifest`), and tells its callers of each
//! change (`PacksEdited`). Shown without a manifest, it lists the packs installed, without
//! switches. Turning off a pack a saved world has on asks first (`PackBrowser::saved`).

use std::sync::Arc;

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input_focus::{tab_navigation::TabIndex, InputFocus},
    prelude::*,
    text::EditableText,
    ui::{InteractionDisabled, Selected},
    ui_widgets::{observe, Activate},
};
use shared::content::{content, PackCategory};
use shared::WorldManifest;

use super::catalog::{is_on, Catalog, Entry, Issue};
use crate::i18n::{tr, trf};
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::dialog::{set_dialog_width, spawn_dialog, Dialog, DialogClosed};
use crate::ui::widgets::list::{spawn_list_card, spawn_scroll_list, CardSelected, WheelStep};
use crate::ui::widgets::raised_bevel;
use crate::ui::widgets::segmented::{spawn_segmented, SegmentChange, Segmented};
use crate::ui::widgets::switch::{switch, Switch, SwitchChange};
use crate::ui::widgets::text_field::{spawn_text_field, value_of, Cancel, TextField};

/// The width of the inspector.
const INSPECTOR_WIDTH: f32 = 320.0;

/// The kinds of entries, in the order the list groups them, with the key of their heading.
const CATEGORIES: [(PackCategory, &str); 6] = [
    (PackCategory::Core, "packs.cat.core"),
    (PackCategory::FeatureModule, "packs.cat.feature_module"),
    (PackCategory::ContentPack, "packs.cat.content_pack"),
    (PackCategory::Mod, "packs.cat.mod"),
    (PackCategory::Minigame, "packs.cat.minigame"),
    (PackCategory::ResourcePack, "packs.cat.resource_pack"),
];

/// Which entries the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Enabled,
    Disabled,
    /// Those on that something keeps from working.
    Issues,
}

impl Filter {
    const ALL: [Filter; 4] = [
        Filter::All,
        Filter::Enabled,
        Filter::Disabled,
        Filter::Issues,
    ];

    fn key(self) -> &'static str {
        match self {
            Filter::All => "packs.filter.all",
            Filter::Enabled => "packs.filter.enabled",
            Filter::Disabled => "packs.filter.disabled",
            Filter::Issues => "packs.filter.issues",
        }
    }
}

/// A browser of the packs, and what it shows.
#[derive(Component)]
pub struct PackBrowser {
    pub catalog: Arc<Catalog>,
    /// The manifest it edits; `None` lists the packs installed, without switches.
    pub manifest: Option<WorldManifest>,
    /// The manifest of the world as it is saved: turning off what it has on asks first.
    pub saved: Option<WorldManifest>,
    /// Whether the player asked to back the world up before a pack is turned off.
    pub backup: bool,
    /// The entry the inspector shows.
    pub selected: Option<String>,
    /// Set once the manifest changed: the switches, the badges and the inspector follow it.
    pub stale: bool,
    filter: Filter,
    /// What the search field holds, in lower case.
    search: String,
    search_input: Entity,
    list: Entity,
    inspector: Entity,
    font: Handle<Font>,
    /// Set once the filter or the search changed: the cards are built again.
    rows_stale: bool,
}

/// Triggered once Escape was pressed in the search field: the screen of the browser leaves.
#[derive(Event)]
pub struct LeaveScreen;

/// Triggered on a browser once the player changed its manifest.
#[derive(EntityEvent)]
pub struct PacksEdited {
    pub entity: Entity,
}

/// The card of the entry of this id.
#[derive(Component)]
struct EntryCard {
    id: String,
}

/// The switch of the entry of this id, in the browser `browser`.
#[derive(Component)]
struct EntrySwitch {
    browser: Entity,
    id: String,
}

/// The badge of the issues of the entry of this id, in the browser `browser`.
#[derive(Component)]
struct EntryIssues {
    browser: Entity,
    id: String,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (follow_the_search, refresh_pack_browsers)
            .chain()
            .run_if(any_with_component::<PackBrowser>),
    );
}

fn text_font(font: &Handle<Font>, size: f32) -> TextFont {
    TextFont {
        font: font.clone().into(),
        font_size: px(size).into(),
        ..default()
    }
}

/// Spawns a browser of the packs of `catalog`, without a parent, and returns its root, which
/// grows to fill its parent. With a `manifest`, its cards have switches and its filter.
pub fn spawn_pack_browser(
    commands: &mut Commands,
    catalog: Arc<Catalog>,
    manifest: Option<WorldManifest>,
    font: Handle<Font>,
) -> Entity {
    let root = commands
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            min_height: px(0),
            row_gap: px(theme::space_m()),
            ..default()
        })
        .id();
    let toolbar = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    if manifest.is_some() {
        let filters = Filter::ALL.map(|filter| tr(filter.key()));
        let group = spawn_segmented(
            commands,
            &Segmented {
                label: tr("packs.filter.all"),
                options: &filters,
                selected: 0,
            },
            font.clone(),
        );
        commands.entity(group).insert(ChildOf(toolbar)).observe(
            move |change: On<SegmentChange>, mut browsers: Query<&mut PackBrowser>| {
                if let Ok(mut browser) = browsers.get_mut(root) {
                    browser.filter = Filter::ALL[change.index];
                    browser.rows_stale = true;
                }
            },
        );
    }
    let search = spawn_text_field(
        commands,
        &TextField {
            label: tr("packs.search_placeholder"),
            placeholder: tr("packs.search_placeholder"),
            max_characters: Some(40),
            font: font.clone(),
            font_size: theme::font_m(),
            reserve_error: false,
        },
    );
    // Escape in the field leaves the screen, as Escape elsewhere does
    commands
        .entity(search.input)
        .observe(|_: On<Cancel>, mut commands: Commands| {
            commands.trigger(LeaveScreen);
        });
    commands
        .entity(search.root)
        .insert(ChildOf(toolbar))
        .entry::<Node>()
        .and_modify(|mut node| {
            node.width = px(280.0);
            node.margin = UiRect::left(Val::Auto);
        });
    let body = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::space_l()),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    let scroll = spawn_scroll_list(commands, WheelStep::Item);
    commands.entity(scroll.frame).insert(ChildOf(body));
    commands
        .entity(scroll.list)
        .insert((
            AccessibilityNode(accesskit::Node::new(Role::ListBox)),
            AccessibleLabel::new(tr("packs.title")),
        ))
        .observe(
            move |selected: On<CardSelected>,
                  cards: Query<&EntryCard>,
                  mut browsers: Query<&mut PackBrowser>| {
                let (Ok(card), Ok(mut browser)) =
                    (cards.get(selected.card), browsers.get_mut(root))
                else {
                    return;
                };
                browser.selected = Some(card.id.clone());
                browser.stale = true;
            },
        );
    let inspector = commands
        .spawn((
            Node {
                width: px(INSPECTOR_WIDTH),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(theme::space_l())),
                border: UiRect::all(px(theme::bevel_width())),
                row_gap: px(theme::space_s()),
                ..default()
            },
            BackgroundColor(theme::panel()),
            raised_bevel(),
            ChildOf(body),
        ))
        .id();
    commands.entity(root).insert(PackBrowser {
        catalog,
        manifest,
        saved: None,
        backup: false,
        selected: None,
        stale: true,
        filter: Filter::All,
        search: String::new(),
        search_input: search.input,
        list: scroll.list,
        inspector,
        font,
        rows_stale: true,
    });
    root
}

/// Whether the list shows `entry` under `filter` and the lower-case `search`.
fn shown(
    catalog: &Catalog,
    manifest: Option<&WorldManifest>,
    entry: &Entry,
    (filter, search): (Filter, &str),
) -> bool {
    let found = search.is_empty()
        || entry.name().to_lowercase().contains(search)
        || entry.id.to_lowercase().contains(search);
    let Some(manifest) = manifest else {
        return found;
    };
    found
        && match filter {
            Filter::All => true,
            Filter::Enabled => is_on(manifest, &entry.id),
            Filter::Disabled => !is_on(manifest, &entry.id),
            Filter::Issues => !catalog.issues(manifest, &entry.id).is_empty(),
        }
}

/// Keeps the search of each browser on what its field holds.
fn follow_the_search(mut browsers: Query<&mut PackBrowser>, texts: Query<&EditableText>) {
    for mut browser in &mut browsers {
        let typed = value_of(&texts, browser.search_input).trim().to_lowercase();
        if typed != browser.search {
            browser.search = typed;
            browser.rows_stale = true;
        }
    }
}

/// Builds the cards of the browsers whose filter or search changed again, and brings the
/// switches, the badges and the inspector of those whose manifest changed in step.
fn refresh_pack_browsers(
    mut browsers: Query<(Entity, &mut PackBrowser)>,
    mut switches: Query<(&EntrySwitch, &mut Switch)>,
    mut badges: Query<(&EntryIssues, &mut Node)>,
    mut commands: Commands,
) {
    for (root, mut browser) in &mut browsers {
        if browser.rows_stale {
            browser.rows_stale = false;
            browser.stale = true;
            spawn_cards(&mut commands, root, &browser);
            // the badges are spawned shown as they should be
        } else if browser.stale {
            let manifest = browser.manifest.as_ref();
            for (entry, mut switch) in &mut switches {
                if entry.browser != root {
                    continue;
                }
                let on = manifest.is_some_and(|manifest| is_on(manifest, &entry.id));
                if switch.value != on {
                    switch.value = on;
                }
            }
            for (entry, mut node) in &mut badges {
                if entry.browser != root {
                    continue;
                }
                let display = match manifest {
                    Some(manifest) if !browser.catalog.issues(manifest, &entry.id).is_empty() => {
                        Display::Flex
                    }
                    _ => Display::None,
                };
                node.display = display;
            }
        }
        if browser.stale {
            browser.stale = false;
            spawn_inspector(&mut commands, root, &browser);
        }
    }
}

/// A badge: a short word on a coloured plate.
fn badge(label: &str, color: Color, font: &Handle<Font>) -> impl Bundle {
    (
        Node {
            padding: UiRect::axes(px(theme::space_xs()), px(0)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(color.with_alpha(0.25)),
        children![(
            Text::new(label),
            text_font(font, theme::font_s()),
            TextColor(color),
            TextLayout::no_wrap(),
        )],
    )
}

/// Spawns the cards of the entries `browser` shows, grouped by kind under their headings, in
/// place of those it showed.
fn spawn_cards(commands: &mut Commands, root: Entity, browser: &PackBrowser) {
    let list = browser.list;
    let font = &browser.font;
    commands.entity(list).despawn_related::<Children>();
    let manifest = browser.manifest.as_ref();
    for (category, key) in CATEGORIES {
        let entries: Vec<&Entry> = browser
            .catalog
            .entries
            .iter()
            .filter(|entry| entry.category == category)
            .filter(|entry| {
                shown(
                    &browser.catalog,
                    manifest,
                    entry,
                    (browser.filter, browser.search.as_str()),
                )
            })
            .collect();
        if entries.is_empty() {
            continue;
        }
        commands.spawn((
            Text::new(tr(key)),
            text_font(font, theme::font_s()),
            TextColor(theme::muted()),
            Node {
                margin: UiRect::top(px(theme::space_s())),
                ..default()
            },
            ChildOf(list),
        ));
        for entry in entries {
            let card = spawn_list_card(commands, list, entry.name());
            commands.entity(card).insert(EntryCard {
                id: entry.id.clone(),
            });
            if browser.selected.as_deref() == Some(entry.id.as_str()) {
                commands.entity(card).insert((Selected, TabIndex(0)));
            }
            let words = commands
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        flex_grow: 1.0,
                        min_width: px(0),
                        row_gap: px(theme::space_xs()),
                        ..default()
                    },
                    ChildOf(card),
                ))
                .id();
            let title = commands
                .spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: px(theme::space_s()),
                        flex_wrap: FlexWrap::Wrap,
                        ..default()
                    },
                    ChildOf(words),
                ))
                .id();
            commands.spawn((
                Text::new(entry.name()),
                text_font(font, theme::font_m()),
                TextColor(theme::text()),
                ChildOf(title),
            ));
            if entry.locked {
                commands.spawn((
                    badge(tr("packs.locked"), theme::muted(), font),
                    ChildOf(title),
                ));
            }
            if entry.wasm {
                commands.spawn((
                    badge(tr("packs.badge.wasm"), theme::accent(), font),
                    ChildOf(title),
                ));
            }
            let has_issues = manifest
                .is_some_and(|manifest| !browser.catalog.issues(manifest, &entry.id).is_empty());
            commands
                .spawn((
                    badge(tr("packs.badge.issue"), theme::danger(), font),
                    EntryIssues {
                        browser: root,
                        id: entry.id.clone(),
                    },
                    ChildOf(title),
                ))
                .entry::<Node>()
                .and_modify(move |mut node| {
                    if !has_issues {
                        node.display = Display::None;
                    }
                });
            commands.spawn((
                Text::new(entry.summary()),
                text_font(font, theme::font_s()),
                TextColor(theme::muted()),
                TextLayout::linebreak(LineBreak::WordOrCharacter),
                ChildOf(words),
            ));
            if let Some(manifest) = manifest {
                spawn_entry_switch(commands, root, card, entry, is_on(manifest, &entry.id));
            }
        }
    }
}

/// Spawns the switch of `entry` at the end of its `card`: disabled when it is locked.
fn spawn_entry_switch(
    commands: &mut Commands,
    root: Entity,
    card: Entity,
    entry: &Entry,
    on: bool,
) {
    let id = entry.id.clone();
    let mut toggle = commands.spawn((
        switch(entry.name(), on),
        EntrySwitch {
            browser: root,
            id: id.clone(),
        },
        ChildOf(card),
    ));
    if entry.locked {
        toggle.insert(InteractionDisabled);
        return;
    }
    toggle.observe(
        move |change: On<SwitchChange>,
              mut browsers: Query<&mut PackBrowser>,
              assets: Res<AssetServer>,
              focus: Res<InputFocus>,
              mut commands: Commands| {
            let Ok(mut browser) = browsers.get_mut(root) else {
                return;
            };
            let asks = !change.value
                && browser
                    .saved
                    .as_ref()
                    .is_some_and(|saved| is_on(saved, &id));
            if asks {
                // on until the player confirms
                browser.stale = true;
                open_disable_dialog(&mut commands, &assets, &focus, root, id.clone());
            } else {
                set_entry(&mut browser, &id, change.value);
                commands.trigger(PacksEdited { entity: root });
            }
        },
    );
}

/// Turns the entry `id` of the manifest of `browser` on or off.
fn set_entry(browser: &mut PackBrowser, id: &str, on: bool) {
    let catalog = Arc::clone(&browser.catalog);
    if let Some(manifest) = browser.manifest.as_mut() {
        catalog.set_on(manifest, id, on);
        browser.stale = true;
    }
}

/// Asks before turning off the entry `id` that the saved world has on: Disable turns it off,
/// Back up the world first too, and backs the world up before it is saved.
fn open_disable_dialog(
    commands: &mut Commands,
    assets: &AssetServer,
    focus: &InputFocus,
    root: Entity,
    id: String,
) {
    let body = format!(
        "{}\n\n{}",
        tr("packs.disable_modal.body"),
        tr("packs.disable_modal.chunks_note")
    );
    let dialog = Dialog {
        title: tr("packs.disable_modal.title"),
        body: &body,
        actions: &[
            (tr("common.cancel"), ButtonVariant::Default),
            (tr("packs.disable_modal.backup"), ButtonVariant::Default),
            (tr("packs.disable_modal.confirm"), ButtonVariant::Danger),
        ],
        focused: 0,
    };
    let dialog = spawn_dialog(commands, &dialog, assets.load(FONT_PATH), focus);
    set_dialog_width(commands, dialog, 520.0);
    commands.entity(dialog).observe(
        move |closed: On<DialogClosed>,
              mut browsers: Query<&mut PackBrowser>,
              mut commands: Commands| {
            let Ok(mut browser) = browsers.get_mut(root) else {
                return;
            };
            match closed.action {
                Some(1) => browser.backup = true,
                Some(2) => {}
                _ => return,
            }
            set_entry(&mut browser, &id, false);
            commands.trigger(PacksEdited { entity: root });
        },
    );
}

/// Shows the selected entry of `browser` in its inspector, in place of what it showed.
fn spawn_inspector(commands: &mut Commands, root: Entity, browser: &PackBrowser) {
    let pane = browser.inspector;
    let font = &browser.font;
    commands.entity(pane).despawn_related::<Children>();
    let line = |commands: &mut Commands, content: &str, size: f32, color: Color| {
        commands.spawn((
            Text::new(content),
            text_font(font, size),
            TextColor(color),
            TextLayout::linebreak(LineBreak::WordOrCharacter),
            ChildOf(pane),
        ));
    };
    let Some(entry) = browser
        .selected
        .as_deref()
        .and_then(|id| browser.catalog.entry(id))
    else {
        line(
            commands,
            tr("packs.inspector.no_selection"),
            theme::font_m(),
            theme::muted(),
        );
        return;
    };
    let category = CATEGORIES
        .iter()
        .find(|(category, _)| *category == entry.category)
        .map_or("", |&(_, key)| tr(key));
    line(commands, entry.name(), theme::font_l(), theme::text());
    line(
        commands,
        &format!("{category} · {}", entry.version),
        theme::font_s(),
        theme::muted(),
    );
    if let Some(manifest) = &browser.manifest {
        let state = if is_on(manifest, &entry.id) {
            "packs.enabled"
        } else {
            "packs.disabled"
        };
        line(commands, tr(state), theme::font_s(), theme::accent());
    }
    line(commands, entry.summary(), theme::font_m(), theme::text());
    let counts = content().module_content_counts(&entry.id);
    line(
        commands,
        &trf(
            "packs.inspector.adds",
            &[
                ("blocks", &counts.blocks),
                ("items", &counts.items),
                ("mobs", &counts.mobs),
                ("recipes", &counts.recipes),
            ],
        ),
        theme::font_s(),
        theme::muted(),
    );
    let issues = browser
        .manifest
        .as_ref()
        .map(|manifest| browser.catalog.issues(manifest, &entry.id))
        .unwrap_or_default();
    let name_of = |id: &str| {
        browser
            .catalog
            .entry(id)
            .map_or_else(|| id.to_string(), |entry| entry.name().to_string())
    };
    for (key, ids) in [
        ("packs.inspector.requires", &entry.requires),
        ("packs.inspector.optional", &entry.optional),
        ("packs.inspector.conflicts", &entry.conflicts),
    ] {
        line(commands, tr(key), theme::font_s(), theme::muted());
        if ids.is_empty() {
            line(
                commands,
                tr("packs.inspector.none"),
                theme::font_s(),
                theme::text(),
            );
        }
        for id in ids {
            let wrong = issues
                .iter()
                .any(|issue| matches!(issue, Issue::Missing(other) | Issue::Conflict(other) if other == id));
            let color = if wrong {
                theme::danger()
            } else {
                theme::text()
            };
            line(commands, &name_of(id), theme::font_s(), color);
            let missing = issues
                .iter()
                .any(|issue| matches!(issue, Issue::Missing(other) if other == id));
            if missing && browser.catalog.entry(id).is_some() {
                let label = format!("{} {}", tr("packs.inspector.enable_dep"), name_of(id));
                let dependency = id.clone();
                commands.spawn((
                    button(&label, ButtonVariant::Primary, font.clone()),
                    ChildOf(pane),
                    observe(
                        move |_: On<Activate>,
                              mut browsers: Query<&mut PackBrowser>,
                              mut commands: Commands| {
                            if let Ok(mut browser) = browsers.get_mut(root) {
                                set_entry(&mut browser, &dependency, true);
                                commands.trigger(PacksEdited { entity: root });
                            }
                        },
                    ),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shared::features::ids;

    use super::*;

    #[test]
    fn the_filters_and_the_search_choose_the_cards() {
        let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data");
        let catalog = Catalog::load(&data);
        let classic = catalog.manifest_of(catalog.experience("classic").unwrap());
        let magic = catalog.entry(ids::MAGIC).unwrap();
        let core = catalog.entry(ids::CORE).unwrap();
        let shows =
            |entry, filter, search| shown(&catalog, Some(&classic), entry, (filter, search));
        assert!(shows(magic, Filter::All, ""));
        assert!(shows(magic, Filter::Disabled, ""));
        assert!(!shows(magic, Filter::Enabled, ""));
        assert!(shows(core, Filter::Enabled, ""));
        assert!(!shows(core, Filter::Issues, ""));
        assert!(shows(magic, Filter::All, "magic"));
        assert!(!shows(magic, Filter::All, "zzz"));
        // the packs installed show whatever the filter
        assert!(shown(&catalog, None, magic, (Filter::Enabled, "")));
    }
}
