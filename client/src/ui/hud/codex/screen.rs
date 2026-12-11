//! The Codex in its tab of the Journal (`ui/menus/journal.rs`): its sections at the left, the list
//! of the pages of the section with its search, and the page chosen, under a bar with the back
//! button and the link to the wiki.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    prelude::*,
    text::EditableText,
    ui::{InteractionDisabled, Selected},
    ui_widgets::{observe, Activate},
};

use super::pages::{entries, entry_name, matches, page_on, spawn_page, PageContext};
use super::text::{open_on_the_web, LinkHost};
use super::{shown_biomes, CodexPage, CodexState, Section, CODEX_TITLE, WIKI_URL};
use crate::i18n::{tr, trf};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::progress::PlayerProgress;
use crate::ui::hud::UIMode;
use crate::ui::menus::journal::{JournalTab, OpenJournal};
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::list::{
    spawn_list_card, spawn_scroll_list, spawn_scroll_page, CardSelected, WheelStep,
};
use crate::ui::widgets::text_field::{set_text, spawn_text_field, TextField};
use crate::world::{MaterialResource, WorldBiomes};

const NAV_WIDTH: f32 = 170.0;
const LIST_WIDTH: f32 = 260.0;

/// The root of the Codex, in its tab of the Journal.
#[derive(Component)]
pub struct CodexRoot;

/// A button of a section, at the left.
#[derive(Component)]
pub struct SectionButton(pub Section);

/// The column of the buttons of the sections.
#[derive(Component)]
pub struct SectionNav;

/// The input of the search.
#[derive(Component)]
pub struct CodexSearchField;

/// The list of the pages of the section.
#[derive(Component)]
pub struct CodexList;

/// A card of the list, and its page.
#[derive(Component)]
pub struct CodexEntry(pub CodexPage);

/// The column the page is drawn in.
#[derive(Component)]
pub struct CodexPageBody;

/// The back button.
#[derive(Component)]
pub struct BackButton;

/// The button opening the page on the wiki.
#[derive(Component)]
pub struct WikiButton;

/// Opens the Journal on the Codex, on `page` if there is one; from the button `opener`, which
/// gets the focus back when the Journal closes.
pub struct OpenCodex {
    pub page: Option<CodexPage>,
    pub opener: Option<Entity>,
}

impl Command for OpenCodex {
    type Out = ();

    fn apply(self, world: &mut World) {
        if let Some(page) = self.page {
            world.resource_mut::<CodexState>().open(page);
        }
        OpenJournal {
            tab: Some(JournalTab::Codex),
            opener: self.opener,
        }
        .apply(world);
    }
}

/// Whether the Codex shows.
pub fn codex_open(roots: Query<(), With<CodexRoot>>) -> bool {
    !roots.is_empty()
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

/// Spawns the Codex under `parent`, which it fills, and returns the field of its search, which
/// takes the focus when the Journal opens on it.
pub fn spawn_codex(
    commands: &mut Commands,
    assets: &AssetServer,
    state: &CodexState,
    parent: Entity,
) -> Entity {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            CodexRoot,
            Name::new("Codex"),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0),
                row_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();

    // the bar: the back and the wiki buttons, at the right
    let bar = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::FlexEnd,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        BackButton,
        button(tr("codex.back"), ButtonVariant::Default, font.clone()),
        observe(|_: On<Activate>, mut state: ResMut<CodexState>| {
            state.back();
        }),
        ChildOf(bar),
    ));
    commands.spawn((
        WikiButton,
        button(tr("codex.wiki"), ButtonVariant::Default, font.clone()),
        observe(|_: On<Activate>, state: Res<CodexState>| {
            let path = state
                .page
                .as_ref()
                .map(CodexPage::wiki_path)
                .unwrap_or_default();
            open_on_the_web(&format!("{WIKI_URL}{path}"));
        }),
        ChildOf(bar),
    ));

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
    commands.spawn((
        SectionNav,
        AccessibilityNode(accesskit::Node::new(Role::TabList)),
        AccessibleLabel::new(tr(CODEX_TITLE)),
        Node {
            width: px(NAV_WIDTH),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_s()),
            ..default()
        },
        ChildOf(body),
    ));

    let middle = commands
        .spawn((
            Node {
                width: px(LIST_WIDTH),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(body),
        ))
        .id();
    let field = spawn_text_field(
        commands,
        &TextField {
            label: tr("codex.search"),
            placeholder: tr("codex.search"),
            max_characters: Some(40),
            font: font.clone(),
            font_size: theme::font_s(),
            reserve_error: false,
        },
    );
    commands.entity(field.root).insert(ChildOf(middle));
    commands.entity(field.input).insert(CodexSearchField);
    let query = state.query.clone();
    if !query.is_empty() {
        commands
            .entity(field.input)
            .queue(move |mut entity: EntityWorldMut| {
                if let Some(mut text) = entity.get_mut::<EditableText>() {
                    set_text(&mut text, &query);
                }
            });
    }
    let list = spawn_scroll_list(commands, WheelStep::Item);
    commands.entity(list.frame).insert(ChildOf(middle));
    commands
        .entity(list.list)
        .insert((
            CodexList,
            AccessibilityNode(accesskit::Node::new(Role::List)),
            AccessibleLabel::new(tr(CODEX_TITLE)),
        ))
        .observe(select_entry);

    let (page_frame, page_column) = spawn_scroll_page(commands, theme::space_s());
    commands.entity(page_frame).insert((
        Node {
            flex_grow: 1.0,
            min_width: px(0),
            min_height: px(0),
            ..default()
        },
        ChildOf(body),
    ));
    commands
        .entity(page_column)
        .insert((CodexPageBody, LinkHost::Codex));

    field.input
}

/// A card of the list chosen shows its page, without going on the history: the history is of
/// the links followed.
fn select_entry(
    selected: On<CardSelected>,
    entries: Query<&CodexEntry>,
    mut state: ResMut<CodexState>,
) {
    if let Ok(entry) = entries.get(selected.card) {
        if state.page.as_ref() != Some(&entry.0) {
            state.page = Some(entry.0.clone());
        }
    }
}

/// Keeps the search of the state up to date with its field.
pub fn read_codex_search(
    fields: Query<&EditableText, (With<CodexSearchField>, Changed<EditableText>)>,
    mut state: ResMut<CodexState>,
) {
    for text in &fields {
        let query = text.value().to_string();
        if state.query != query {
            state.query = query;
        }
    }
}

/// Whether the player met a creature, for the bestiary: all are shown until the server told
/// the progress.
fn seen_by(progress: &PlayerProgress) -> impl Fn(shared::world::MobKind) -> bool + '_ {
    move |kind| progress.0.as_ref().is_none_or(|p| p.has_seen(kind))
}

/// How many creatures the player met, which redraw the list and the page when it grows.
fn seen_count(progress: &PlayerProgress) -> usize {
    progress.0.as_ref().map_or(usize::MAX, |p| p.seen.len())
}

/// What the list was last built for, and in which list: the Codex is spawned again each time its
/// tab shows.
#[derive(Default, PartialEq)]
pub struct ListBuilt {
    list: Option<Entity>,
    section: Option<Section>,
    query: String,
    seen: usize,
}

/// Builds the buttons of the sections and the list of the section again when the section, the
/// search or the creatures met change.
#[allow(clippy::too_many_arguments)]
pub fn show_codex_list(
    state: Res<CodexState>,
    progress: Res<PlayerProgress>,
    features: Option<Res<shared::ActiveFeatures>>,
    world: Option<Res<WorldBiomes>>,
    nav: Single<Entity, With<SectionNav>>,
    list: Single<Entity, With<CodexList>>,
    assets: Res<AssetServer>,
    mut built: Local<ListBuilt>,
    mut fields: Query<&mut EditableText, With<CodexSearchField>>,
    mut commands: Commands,
) {
    let seen_count = seen_count(&progress);
    let now = ListBuilt {
        list: Some(*list),
        section: Some(state.section),
        query: state.query.clone(),
        seen: seen_count,
    };
    if *built == now {
        return;
    }
    let section_changed = built.section != now.section || built.list != now.list;
    *built = now;
    let font: Handle<Font> = assets.load(FONT_PATH);
    // A section chosen anew starts unfiltered: its field too
    if state.query.is_empty() {
        for mut text in &mut fields {
            if !text.value().to_string().is_empty() {
                set_text(&mut text, "");
            }
        }
    }
    if section_changed {
        commands.entity(*nav).despawn_related::<Children>();
        for section in Section::ALL {
            let variant = if section == state.section {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Ghost
            };
            let button_entity = commands
                .spawn((
                    SectionButton(section),
                    button(section.label(), variant, font.clone()),
                    observe(choose_section),
                    ChildOf(*nav),
                ))
                .id();
            // the theme's padding, but aligned left
            commands
                .entity(button_entity)
                .entry::<Node>()
                .and_modify(|mut node| node.justify_content = JustifyContent::FlexStart);
        }
    }
    commands.entity(*list).despawn_related::<Children>();
    let seen = seen_by(&progress);
    let biomes = shown_biomes(world.as_deref());
    let shown: Vec<CodexPage> = entries(state.section, &biomes)
        .into_iter()
        // what the modules and the packs off in the world bring is left out
        .filter(|page| page_on(page, features.as_deref()))
        .filter(|page| matches(&state.query, page))
        // a creature not met is found by no search
        .filter(|page| state.query.is_empty() || entry_name(page, &seen) == page.title())
        .collect();
    if shown.is_empty() {
        let message = if state.query.is_empty() {
            tr("codex.empty").to_string()
        } else {
            trf("codex.no_match", &[("query", &state.query)])
        };
        commands.spawn((
            text(message, theme::font_s(), theme::muted(), &font),
            Node {
                margin: UiRect::all(px(theme::space_m())),
                ..default()
            },
            ChildOf(*list),
        ));
        return;
    }
    for page in shown {
        let name = entry_name(&page, &seen);
        let card = spawn_list_card(&mut commands, *list, &name);
        commands.entity(card).insert(CodexEntry(page.clone()));
        if state.page.as_ref() == Some(&page) {
            commands.entity(card).insert(Selected);
        }
        commands.entity(card).insert(Node {
            border: UiRect::all(px(theme::bevel_width())),
            padding: UiRect::axes(px(theme::space_m()), px(theme::space_s())),
            align_items: AlignItems::Center,
            ..default()
        });
        commands.spawn((
            text(name, theme::font_s(), theme::text(), &font),
            ChildOf(card),
        ));
    }
}

/// A button of a section chosen shows its list.
fn choose_section(
    activate: On<Activate>,
    buttons: Query<&SectionButton>,
    mut state: ResMut<CodexState>,
) {
    if let Ok(button) = buttons.get(activate.entity) {
        if state.section != button.0 {
            state.section = button.0;
            state.query.clear();
        }
    }
}

/// Draws the page chosen again when it changes, and enables the back and the wiki buttons.
#[allow(clippy::too_many_arguments)]
pub fn show_codex_page(
    state: Res<CodexState>,
    progress: Res<PlayerProgress>,
    body: Single<(Entity, &ChildOf), With<CodexPageBody>>,
    back: Single<Entity, With<BackButton>>,
    wiki: Single<Entity, With<WikiButton>>,
    materials: Res<MaterialResource>,
    world: Option<Res<WorldBiomes>>,
    assets: Res<AssetServer>,
    mut scrolls: Query<&mut ScrollPosition>,
    mut built: Local<Option<(Entity, Option<CodexPage>, usize)>>,
    mut commands: Commands,
) {
    let seen_count = seen_count(&progress);
    let now = (body.0, state.page.clone(), seen_count);
    if built.as_ref() == Some(&now) {
        return;
    }
    *built = Some(now);
    let enable = |commands: &mut Commands, entity: Entity, on: bool| {
        if on {
            commands.entity(entity).remove::<InteractionDisabled>();
        } else {
            commands.entity(entity).insert(InteractionDisabled);
        }
    };
    enable(&mut commands, *back, !state.history.is_empty());
    enable(&mut commands, *wiki, state.page.is_some());
    let (body, frame) = *body;
    commands.entity(body).despawn_related::<Children>();
    if let Ok(mut scroll) = scrolls.get_mut(frame.parent()) {
        *scroll = ScrollPosition::default();
    }
    if let Ok(mut scroll) = scrolls.get_mut(body) {
        *scroll = ScrollPosition::default();
    }
    let font: Handle<Font> = assets.load(FONT_PATH);
    let Some(page) = &state.page else {
        commands.spawn((
            text(tr("codex.pick"), theme::font_s(), theme::muted(), &font),
            ChildOf(body),
        ));
        return;
    };
    let seen = seen_by(&progress);
    let biomes = shown_biomes(world.as_deref());
    let ctx = PageContext {
        atlas: materials.items.as_ref(),
        font,
        assets: &assets,
        seen: &seen,
        biomes: &biomes,
    };
    spawn_page(&mut commands, body, page, true, &ctx);
}

/// Backspace goes back through the history, while the search does not take it.
pub fn codex_keys(
    keys: Res<ButtonInput<KeyCode>>,
    ui_mode: Res<UIMode>,
    mut state: ResMut<CodexState>,
) {
    if *ui_mode != UIMode::Typing && keys.just_pressed(KeyCode::Backspace) {
        state.back();
    }
}
