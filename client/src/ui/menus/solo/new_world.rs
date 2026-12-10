//! The New World screen (`MenuState::NewWorld`), opened by New world on the Singleplayer screen.
//! Four tabs: General (the name, the seed, the game mode, the difficulty and the world type, as
//! the quick dialog of Ctrl+N has them), Experience (a ready-made choice of modules, packs and
//! rules), Packs (each module and pack on or off) and Rules. A change of the packs or the rules
//! away from the experience makes the world a custom one, which Reset to the experience undoes.
//! Create World writes the world with its manifest and plays it.

use std::sync::Arc;

use bevy::{
    input_focus::{
        tab_navigation::{TabGroup, TabIndex},
        AutoFocus,
    },
    prelude::*,
    text::{EditableText, EditableTextFilter},
    ui::Selected,
    ui_widgets::{observe, Activate, SelectAllOnFocus},
};
use shared::features::FULL_EXPERIENCE;
use shared::world::hostiles::Difficulty;
use shared::{ActiveFeatures, GameFolderPaths, WorldManifest};

use super::super::background::menu_background;
use super::super::packs::browser::{spawn_pack_browser, PackBrowser, PacksEdited};
use super::super::packs::catalog::Catalog;
use super::super::packs::spawn_tab_pages;
use super::super::rules::{spawn_rules_editor, RuleEdited, RulesEditor, RulesEditorSpec};
use super::super::worlds::{
    check_world_name, create_world, free_world_name, list_worlds, parse_seed, NewWorldOptions,
    MAX_WORLD_NAME_LENGTH,
};
use super::super::{modal_open, text, MenuState};
use super::dialogs::{create_failure, spawn_world_choice, DIFFICULTIES, GAME_MODES, WORLD_TYPES};
use super::SelectedWorld;
use crate::constants::SAVE_PATH;
use crate::i18n::{language, tr, trf};
use crate::network::prepare::{play_world, Backstage};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::hints::HINT_BAR_HEIGHT;
use crate::ui::widgets::list::{
    spawn_list_card, spawn_scroll_list, spawn_scroll_page, CardSelected, WheelStep,
};
use crate::ui::widgets::tabs::Tabs;
use crate::ui::widgets::text_field::{
    set_text, spawn_text_field, text_field_focused, value_of, Cancel, FieldError, TextField,
};
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// The most digits a seed has: a `u32` has at most 10.
const SEED_DIGITS: usize = 10;

/// The world being made, on the root of the screen.
#[derive(Component)]
pub struct NewWorldDraft {
    catalog: Arc<Catalog>,
    /// The experience chosen (`ExperiencePreset::id`).
    preset: String,
    /// The modules, the packs and the rules chosen.
    manifest: WorldManifest,
    /// The game mode, the difficulty and the world type chosen.
    options: NewWorldOptions,
    /// The names of the worlds on disk, which the name may not take.
    others: Vec<String>,
    /// The inputs of the name and the seed.
    name: Entity,
    seed: Entity,
    /// The browser of the packs and the rules editor of the draft.
    browser: Entity,
    editor: Entity,
}

impl NewWorldDraft {
    /// The manifest of the experience chosen, as it comes.
    fn preset_manifest(&self) -> Option<WorldManifest> {
        self.catalog
            .experience(&self.preset)
            .map(|experience| self.catalog.manifest_of(experience))
    }

    /// Whether the modules, the packs and the rules are still those of the experience.
    fn matches_preset(&self) -> bool {
        self.preset_manifest().is_some_and(|preset| {
            preset.rules == self.manifest.rules
                && ActiveFeatures::from_manifest(&preset)
                    == ActiveFeatures::from_manifest(&self.manifest)
        })
    }

    /// The manifest the world is made with: that of a custom world when it left its experience.
    fn final_manifest(&self) -> WorldManifest {
        let mut manifest = self.manifest.clone();
        if !self.matches_preset() {
            manifest.experience = "custom".to_string();
        }
        manifest
    }
}

/// The card of an experience, by its id.
#[derive(Component)]
struct ExperienceCard(String);

/// A line that says what the draft brings: its modules, rules, keys and gauges.
#[derive(Component)]
struct DraftSummary;

/// The line that says the draft left its experience, with Reset to the experience; hidden while
/// it did not.
#[derive(Component)]
struct CustomNote;

/// A field of the draft that Create World found wrong: from then on its error follows its value,
/// whether keys or a phone's keyboard write it (`follow_field_errors`).
#[derive(Component)]
struct FollowedError {
    /// The value its error was given for.
    checked: String,
    /// What is wrong with a value, `None` when nothing.
    check: Box<dyn Fn(&str) -> Option<&'static str> + Send + Sync>,
}

impl FollowedError {
    /// For the name field, whose name may be none of `others`.
    fn name(checked: String, others: Vec<String>) -> Self {
        Self {
            checked,
            check: Box::new(move |value| check_world_name(value, &others).err()),
        }
    }

    /// For the seed field.
    fn seed(checked: String) -> Self {
        Self {
            checked,
            check: Box::new(|value| parse_seed(value).err()),
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnEnter(MenuState::NewWorld), new_world_setup)
        .add_systems(
            Update,
            (show_the_draft, follow_field_errors).run_if(in_state(MenuState::NewWorld)),
        )
        .add_systems(
            Update,
            cancel_on_escape
                .run_if(in_state(MenuState::NewWorld))
                .run_if(not(modal_open))
                .run_if(not(text_field_focused)),
        );
}

/// Spawns the screen, on General, with a free name, a random seed and everything on.
fn new_world_setup(paths: Res<GameFolderPaths>, assets: Res<AssetServer>, mut commands: Commands) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let catalog = Arc::new(Catalog::load(&paths.assets_folder_path));
    let others: Vec<String> = list_worlds(&paths.game_folder_path.join(SAVE_PATH))
        .into_iter()
        .map(|world| world.name)
        .collect();
    let preset = catalog
        .experience(FULL_EXPERIENCE)
        .or(catalog.experiences.first())
        .map(|experience| experience.id.clone())
        .unwrap_or_else(|| FULL_EXPERIENCE.to_string());
    let manifest = catalog
        .experience(&preset)
        .map_or_else(WorldManifest::all_default, |experience| {
            catalog.manifest_of(experience)
        });

    let root = commands
        .spawn((
            menu_background(&assets),
            DespawnOnExit(MenuState::NewWorld),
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
    commands.spawn((
        text(
            tr("new_world.title"),
            theme::font_xl(),
            theme::text(),
            &font,
        ),
        ChildOf(content),
    ));
    let tabs = [
        tr("new_world.tab.general"),
        tr("new_world.tab.experience"),
        tr("new_world.tab.packs"),
        tr("new_world.tab.rules"),
    ];
    let pages = spawn_tab_pages(
        &mut commands,
        content,
        &Tabs {
            label: tr("new_world.title"),
            tabs: &tabs,
            selected: 0,
        },
        &font,
    );

    let (name, seed) = spawn_general(&mut commands, root, pages[0], &others, &font);
    spawn_experience_page(&mut commands, root, pages[1], &catalog, &preset, &font);

    let browser = spawn_pack_browser(
        &mut commands,
        Arc::clone(&catalog),
        Some(manifest.clone()),
        font.clone(),
    );
    commands
        .entity(browser)
        .insert(ChildOf(pages[2]))
        .observe(follow_edited_packs);

    let features = ActiveFeatures::from_manifest(&manifest);
    let editor = spawn_rules_editor(
        &mut commands,
        RulesEditorSpec {
            rules: manifest.rules,
            preset: manifest.rules,
            features,
            editable: true,
        },
        font.clone(),
    );
    commands
        .entity(editor)
        .insert(ChildOf(pages[3]))
        .observe(follow_edited_rule);

    commands.entity(root).insert(NewWorldDraft {
        catalog,
        preset,
        manifest,
        options: NewWorldOptions::default(),
        others,
        name,
        seed,
        browser,
        editor,
    });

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
        button(tr("common.cancel"), ButtonVariant::Default, font.clone()),
        ChildOf(footer),
        observe(|_: On<Activate>, mut menu: ResMut<NextState<MenuState>>| {
            menu.set(MenuState::Solo);
        }),
    ));
    commands.spawn((
        button(tr("new_world.create"), ButtonVariant::Primary, font),
        ChildOf(footer),
        observe(create_the_world),
    ));
}

/// Spawns the General tab in `page`: the name and the seed, the game mode, the difficulty and
/// the world type, and what the experience brings. Returns the inputs of the name and the seed.
fn spawn_general(
    commands: &mut Commands,
    root: Entity,
    page: Entity,
    others: &[String],
    font: &Handle<Font>,
) -> (Entity, Entity) {
    // it scrolls where the screen is short (a phone in landscape), above the buttons
    let (frame, column) = spawn_scroll_page(commands, theme::space_m());
    commands.entity(frame).insert(ChildOf(page));
    let form = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                max_width: px(560.0),
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    let field = |commands: &mut Commands, caption: &str, placeholder: &str, max: usize| {
        let parts = spawn_text_field(
            commands,
            &TextField {
                label: caption,
                placeholder,
                max_characters: Some(max),
                font: font.clone(),
                font_size: theme::font_m(),
                reserve_error: true,
            },
        );
        let column = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::space_xs()),
                    ..default()
                },
                ChildOf(form),
            ))
            .id();
        commands.spawn((
            text(caption, theme::font_s(), theme::muted(), font),
            ChildOf(column),
        ));
        commands.entity(parts.root).insert(ChildOf(column));
        parts.input
    };
    let name = field(commands, tr("worlds.field.name"), "", MAX_WORLD_NAME_LENGTH);
    let seed = field(
        commands,
        tr("worlds.field.seed"),
        tr("worlds.field.seed_random"),
        SEED_DIGITS,
    );
    let free = free_world_name(others);
    commands
        .entity(name)
        .insert((SelectAllOnFocus, AutoFocus))
        .entry::<EditableText>()
        .and_modify(move |mut text| set_text(&mut text, &free));
    commands
        .entity(seed)
        .insert(EditableTextFilter::new(|c: char| c.is_ascii_digit()));
    // Escape in a field leaves the screen, as it closes a dialog
    for input in [name, seed] {
        commands
            .entity(input)
            .observe(|_: On<Cancel>, mut menu: ResMut<NextState<MenuState>>| {
                menu.set(MenuState::Solo);
            });
    }

    spawn_world_choice(
        commands,
        (root, form),
        (
            tr("worlds.game_mode"),
            &GAME_MODES.map(|(caption, _)| tr(caption)),
            0,
        ),
        font,
        |draft: &mut NewWorldDraft, index| draft.options.game_mode = GAME_MODES[index].1,
    );
    let normal = DIFFICULTIES
        .iter()
        .position(|&(_, difficulty)| difficulty == Difficulty::default())
        .unwrap_or_default();
    spawn_world_choice(
        commands,
        (root, form),
        (
            tr("worlds.difficulty"),
            &DIFFICULTIES.map(|(caption, _)| tr(caption)),
            normal,
        ),
        font,
        |draft: &mut NewWorldDraft, index| draft.options.difficulty = DIFFICULTIES[index].1,
    );
    spawn_world_choice(
        commands,
        (root, form),
        (
            tr("worlds.world_type"),
            &WORLD_TYPES.map(|(caption, _)| tr(caption)),
            0,
        ),
        font,
        |draft: &mut NewWorldDraft, index| {
            draft.options.generation.preset = WORLD_TYPES[index].1.clone();
        },
    );
    commands.spawn((
        DraftSummary,
        text("", theme::font_s(), theme::accent(), font),
        ChildOf(column),
    ));
    (name, seed)
}

/// Spawns the Experience tab in `page`: a card per experience, `preset` selected, what the
/// draft brings, and the note of a custom choice.
fn spawn_experience_page(
    commands: &mut Commands,
    root: Entity,
    page: Entity,
    catalog: &Catalog,
    preset: &str,
    font: &Handle<Font>,
) {
    commands.spawn((
        text(
            tr("new_world.experience.heading"),
            theme::font_l(),
            theme::text(),
            font,
        ),
        ChildOf(page),
    ));
    let scroll = spawn_scroll_list(commands, WheelStep::Item);
    commands.entity(scroll.frame).insert(ChildOf(page));
    commands.entity(scroll.list).observe(
        move |selected: On<CardSelected>,
              cards: Query<&ExperienceCard>,
              mut drafts: Query<&mut NewWorldDraft>,
              mut browsers: Query<&mut PackBrowser>,
              mut editors: Query<&mut RulesEditor>| {
            let (Ok(card), Ok(mut draft)) = (cards.get(selected.card), drafts.get_mut(root)) else {
                return;
            };
            draft.preset = card.0.clone();
            reset_to_preset(&mut draft, &mut browsers, &mut editors);
        },
    );
    let lang = language().code();
    for experience in &catalog.experiences {
        let name = experience.name.get(lang);
        let card = spawn_list_card(commands, scroll.list, name);
        commands
            .entity(card)
            .insert(ExperienceCard(experience.id.clone()));
        if experience.id == preset {
            commands.entity(card).insert((Selected, TabIndex(0)));
        }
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
            ],
        ));
    }
    commands.spawn((
        DraftSummary,
        text("", theme::font_s(), theme::accent(), font),
        ChildOf(page),
    ));
    let note = commands
        .spawn((
            CustomNote,
            Node {
                display: Display::None,
                align_items: AlignItems::Center,
                column_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(page),
        ))
        .id();
    commands.spawn((
        text(
            tr("new_world.experience.custom_note"),
            theme::font_s(),
            theme::muted(),
            font,
        ),
        ChildOf(note),
    ));
    commands.spawn((
        button(
            tr("new_world.experience.reset_preset"),
            ButtonVariant::Default,
            font.clone(),
        ),
        ChildOf(note),
        observe(
            move |_: On<Activate>,
                  mut drafts: Query<&mut NewWorldDraft>,
                  mut browsers: Query<&mut PackBrowser>,
                  mut editors: Query<&mut RulesEditor>| {
                if let Ok(mut draft) = drafts.get_mut(root) {
                    reset_to_preset(&mut draft, &mut browsers, &mut editors);
                }
            },
        ),
    ));
}

/// Puts the modules, the packs and the rules of `draft` back to those of its experience, in its
/// browser and its rules editor too.
fn reset_to_preset(
    draft: &mut NewWorldDraft,
    browsers: &mut Query<&mut PackBrowser>,
    editors: &mut Query<&mut RulesEditor>,
) {
    let Some(manifest) = draft.preset_manifest() else {
        return;
    };
    if let Ok(mut browser) = browsers.get_mut(draft.browser) {
        browser.manifest = Some(manifest.clone());
        browser.stale = true;
    }
    if let Ok(mut editor) = editors.get_mut(draft.editor) {
        editor.rules = manifest.rules;
        editor.preset = manifest.rules;
        editor.features = ActiveFeatures::from_manifest(&manifest);
        editor.dirty = true;
    }
    draft.manifest = manifest;
}

/// Takes the modules and the packs chosen in the browser into the draft, and shows the rules of
/// the modules turned on or off in the rules editor.
fn follow_edited_packs(
    edited: On<PacksEdited>,
    browsers: Query<&PackBrowser>,
    mut drafts: Query<&mut NewWorldDraft>,
    mut editors: Query<&mut RulesEditor>,
) {
    let Some(manifest) = browsers
        .get(edited.entity)
        .ok()
        .and_then(|browser| browser.manifest.clone())
    else {
        return;
    };
    for mut draft in &mut drafts {
        if draft.browser != edited.entity {
            continue;
        }
        if let Ok(mut editor) = editors.get_mut(draft.editor) {
            editor.rules = manifest.rules;
            editor.features = ActiveFeatures::from_manifest(&manifest);
            editor.dirty = true;
        }
        draft.manifest = manifest.clone();
    }
}

/// Takes a rule changed in the rules editor into the draft, and into the manifest of the browser.
fn follow_edited_rule(
    edited: On<RuleEdited>,
    mut drafts: Query<&mut NewWorldDraft>,
    mut browsers: Query<&mut PackBrowser>,
) {
    for mut draft in &mut drafts {
        if draft.editor != edited.entity {
            continue;
        }
        if let Err(err) = draft
            .manifest
            .rules
            .set_by_name(&edited.name, &edited.value)
        {
            warn!("{err}");
            continue;
        }
        let rules = draft.manifest.rules;
        if let Ok(mut browser) = browsers.get_mut(draft.browser) {
            if let Some(manifest) = browser.manifest.as_mut() {
                manifest.rules = rules;
            }
        }
    }
}

/// Shows what the draft brings in its summary lines, and the note of a custom choice while it
/// left its experience.
fn show_the_draft(
    drafts: Query<&NewWorldDraft, Changed<NewWorldDraft>>,
    mut summaries: Query<&mut Text, With<DraftSummary>>,
    mut notes: Query<&mut Node, With<CustomNote>>,
) {
    let Ok(draft) = drafts.single() else {
        return;
    };
    let footprint = draft.catalog.footprint(&draft.manifest);
    let name = draft
        .catalog
        .experience(&draft.preset)
        .map(|experience| experience.name.get(language().code()).to_string())
        .unwrap_or_default();
    let custom = !draft.matches_preset();
    let includes = trf(
        "new_world.experience.includes",
        &[("modules", &footprint.modules), ("rules", &footprint.rules)],
    );
    let impact = trf(
        "new_world.experience.impact",
        &[("keys", &footprint.keys), ("gauges", &footprint.gauges)],
    );
    let summary = format!("{name} · {includes} · {impact}");
    for mut text in &mut summaries {
        if text.0 != summary {
            text.0.clone_from(&summary);
        }
    }
    for mut note in &mut notes {
        note.display = if custom { Display::Flex } else { Display::None };
    }
}

/// Makes the world of the draft and plays it. A name or a seed that cannot be taken, or a
/// failure to write the world, is told under its field and in a toast, the screen staying open.
#[allow(clippy::too_many_arguments)]
fn create_the_world(
    _: On<Activate>,
    drafts: Query<&NewWorldDraft>,
    texts: Query<&EditableText>,
    paths: Res<GameFolderPaths>,
    assets: Res<AssetServer>,
    (backstage, state): (Option<Res<Backstage>>, Res<State<GameState>>),
    mut selected: ResMut<SelectedWorld>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Ok(draft) = drafts.single() else {
        return;
    };
    let fail = |commands: &mut Commands, input: Entity, message: &'static str, followed| {
        commands
            .entity(input)
            .insert((FieldError(Some(message.to_string())), followed));
        show_toast(
            commands,
            tr(message),
            ToastKind::Error,
            assets.load(FONT_PATH),
        );
    };
    let typed = value_of(&texts, draft.name);
    let name = match check_world_name(&typed, &draft.others) {
        Ok(name) => name,
        Err(message) => {
            let followed = FollowedError::name(typed, draft.others.clone());
            return fail(&mut commands, draft.name, message, followed);
        }
    };
    let typed = value_of(&texts, draft.seed);
    let seed = match parse_seed(&typed) {
        Ok(seed) => seed,
        Err(message) => {
            return fail(
                &mut commands,
                draft.seed,
                message,
                FollowedError::seed(typed),
            );
        }
    };
    let saves = paths.game_folder_path.join(SAVE_PATH);
    let options = NewWorldOptions {
        manifest: Some(draft.final_manifest()),
        ..draft.options.clone()
    };
    match create_world(&saves, &name, seed.unwrap_or_else(rand::random), options) {
        Ok(()) => {
            info!("Created the world {name:?}");
            play_world(
                &name,
                backstage.as_deref(),
                state.get(),
                &mut selected,
                &mut commands,
                &mut game,
                &mut menu,
            );
        }
        Err(err) => {
            error!("Could not create the world {name:?}: {err}");
            // another name may be made (one whose folder is not there)
            let followed = FollowedError::name(value_of(&texts, draft.name), draft.others.clone());
            fail(&mut commands, draft.name, create_failure(&err), followed);
        }
    }
}

/// Escape goes back to the Singleplayer screen, making nothing.
/// Gives a field that Create World found wrong the error of its value whenever the value
/// changes: the message goes once the value is mended, rather than staying until the next try.
fn follow_field_errors(mut fields: Query<(&EditableText, &mut FieldError, &mut FollowedError)>) {
    for (text, mut error, mut followed) in &mut fields {
        let value = text.value().to_string();
        if value == followed.checked {
            continue;
        }
        let message = (followed.check)(&value).map(str::to_string);
        if error.0 != message {
            error.0 = message;
        }
        followed.checked = value;
    }
}

fn cancel_on_escape(keys: Res<ButtonInput<KeyCode>>, mut menu: ResMut<NextState<MenuState>>) {
    if keys.just_pressed(KeyCode::Escape) {
        menu.set(MenuState::Solo);
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::ui::menus::worlds::{
        EMPTY_WORLD_NAME, INVALID_SEED, INVALID_WORLD_NAME, WORLD_EXISTS,
    };

    fn error_after_typing(world: &mut World, field: Entity, typed: &str) -> Option<String> {
        // the value written whatever way, as the phone's keyboard writes it
        world.entity_mut(field).insert(EditableText::new(typed));
        world.run_system_once(follow_field_errors).unwrap();
        world.get::<FieldError>(field).unwrap().0.clone()
    }

    #[test]
    fn a_name_refused_by_create_world_loses_its_error_once_mended() {
        let mut world = World::new();
        let field = world
            .spawn((
                EditableText::new("a/b"),
                FieldError(Some(INVALID_WORLD_NAME.to_string())),
                FollowedError::name("a/b".to_string(), vec!["Base".to_string()]),
            ))
            .id();
        assert_eq!(error_after_typing(&mut world, field, "Recette"), None);
        assert_eq!(
            error_after_typing(&mut world, field, "").as_deref(),
            Some(EMPTY_WORLD_NAME)
        );
        assert_eq!(
            error_after_typing(&mut world, field, "base").as_deref(),
            Some(WORLD_EXISTS)
        );
    }

    #[test]
    fn a_seed_refused_by_create_world_loses_its_error_once_mended() {
        let mut world = World::new();
        let field = world
            .spawn((
                EditableText::new("99999999999"),
                FieldError(Some(INVALID_SEED.to_string())),
                FollowedError::seed("99999999999".to_string()),
            ))
            .id();
        assert_eq!(error_after_typing(&mut world, field, "42"), None);
        // past the largest seed again
        assert!(error_after_typing(&mut world, field, "99999999999").is_some());
    }
}
