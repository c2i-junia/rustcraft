//! The world rules as the menus show them (`RulesEditor`): a row per rule, grouped by what it
//! is about, built from the settings of the official modules (`data/content/rustcraft/pack.ron`).
//! A switch for a rule that is on or off, a segmented control for one of a few words, a slider
//! for a number. Simple shows the eight rules everyone knows, Advanced every rule. The rules of a
//! module off are shown greyed, without a control.
//!
//! The New World screen and the Packs screen edit the rules of a manifest with it; the pause
//! menu opens it over the game (`spawn_rules_panel`), where each change is sent to the server as
//! `/gamerule`.

use bevy::{
    input_focus::{tab_navigation::TabGroup, AutoFocus, FocusCause, InputFocus, InputFocusVisible},
    prelude::*,
    ui_widgets::{observe, Activate, ValueChange},
};
use bevy_renet::RenetClient;
use shared::content::{content, manifest::CORE_PACK, LocalizedText, SettingKind};
use shared::messages::{ChatMessageRequest, ClientToServerMessage};
use shared::world::WorldRules;
use shared::ActiveFeatures;

use crate::i18n::{language, tr};
use crate::network::SendGameMessageExtension;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::UiDialog;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::focus::keep_focus_inside;
use crate::ui::widgets::list::spawn_scroll_page;
use crate::ui::widgets::raised_bevel;
use crate::ui::widgets::segmented::{spawn_segmented, SegmentChange, Segmented};
use crate::ui::widgets::slider::{spawn_slider, SliderField, SliderScale};
use crate::ui::widgets::switch::{switch, SwitchChange};

/// The rules Simple shows: those of every world, whatever its modules.
pub const SIMPLE_RULES: [&str; 8] = [
    "pvp",
    "hunger",
    "mob_spawning",
    "natural_regen",
    "fall_damage",
    "item_drops",
    "daylight_cycle",
    "weather",
];

/// What a rule is about, which the rows are grouped by, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RuleGroup {
    Survival,
    World,
    Combat,
    Mobility,
    Magic,
    Other,
}

impl RuleGroup {
    pub const ALL: [RuleGroup; 6] = [
        RuleGroup::Survival,
        RuleGroup::World,
        RuleGroup::Combat,
        RuleGroup::Mobility,
        RuleGroup::Magic,
        RuleGroup::Other,
    ];

    /// The key of its heading.
    pub fn key(self) -> &'static str {
        match self {
            RuleGroup::Survival => "rules.group.survival",
            RuleGroup::World => "rules.group.world",
            RuleGroup::Combat => "rules.group.combat",
            RuleGroup::Mobility => "rules.group.mobility",
            RuleGroup::Magic => "rules.group.magic",
            RuleGroup::Other => "rules.group.other",
        }
    }

    /// The group of the rule `name` of the module `module`.
    fn of(name: &str, module: &str) -> RuleGroup {
        use shared::features::ids;
        match (name, module) {
            ("blinking", _) => RuleGroup::Magic,
            ("pvp" | "combat", _) => RuleGroup::Combat,
            (name, _)
                if WorldRules::MOVE_NAMES.contains(&name) || name.starts_with("rift_pearl") =>
            {
                RuleGroup::Mobility
            }
            (_, ids::SURVIVAL) => RuleGroup::Survival,
            (_, ids::CORE) => RuleGroup::World,
            (_, ids::MAGIC) => RuleGroup::Magic,
            (_, ids::COMBAT) => RuleGroup::Combat,
            _ => RuleGroup::Other,
        }
    }
}

/// A world rule as the menus show it.
#[derive(Clone, Debug, PartialEq)]
pub struct RuleDef {
    /// Its name, as `/gamerule` writes it.
    pub name: String,
    /// The module whose setting it is: off, the rule cannot change.
    pub module: String,
    pub kind: SettingKind,
    /// The label of the setting, for a rule the language files do not name.
    pub label: LocalizedText,
    pub group: RuleGroup,
}

impl RuleDef {
    /// Its label in the language of the game.
    pub fn label(&self) -> String {
        let key = format!("rules.key.{}", self.name);
        match tr(&key) {
            text if text == key => self.label.get(language().code()).to_string(),
            text => text.to_string(),
        }
    }

    /// Whether Simple shows it.
    pub fn simple(&self) -> bool {
        SIMPLE_RULES.contains(&self.name.as_str())
    }
}

/// Every world rule, from the settings of the official modules of the base game, in their
/// order; a rule no setting holds comes last, in the core module.
pub fn rule_defs() -> Vec<RuleDef> {
    let mut defs: Vec<RuleDef> = content()
        .pack_manifests()
        .iter()
        .filter(|pack| pack.id == CORE_PACK)
        .flat_map(|pack| &pack.modules)
        .flat_map(|module| {
            module.settings.iter().filter_map(move |setting| {
                let name = setting.rule.clone()?;
                Some(RuleDef {
                    group: RuleGroup::of(&name, &module.id),
                    name,
                    module: module.id.clone(),
                    kind: setting.kind.clone(),
                    label: setting.label.clone(),
                })
            })
        })
        .collect();
    let defaults = WorldRules::default();
    let names = WorldRules::NAMES
        .iter()
        .chain(&WorldRules::NUMBER_NAMES)
        .chain(&WorldRules::CHOICE_NAMES);
    for &name in names {
        if defs.iter().any(|def| def.name == name) {
            continue;
        }
        let kind = if let Some(value) = defaults.get(name) {
            SettingKind::Bool(value)
        } else if let Some(choices) = WorldRules::choices(name) {
            SettingKind::Enum {
                options: choices.iter().map(|word| word.to_string()).collect(),
                default: defaults.get_choice(name).unwrap_or_default().to_string(),
            }
        } else {
            let default = defaults.get_number(name).unwrap_or_default() as i32;
            SettingKind::Range {
                min: 0,
                max: default.max(1) * 10,
                step: 1,
                default,
            }
        };
        defs.push(RuleDef {
            name: name.to_string(),
            module: shared::features::ids::CORE.to_string(),
            kind,
            label: LocalizedText::plain(name),
            group: RuleGroup::of(name, shared::features::ids::CORE),
        });
    }
    defs
}

/// The label of the word `option` of the rule `name`: its text in the language files
/// (`rules.choice.<rule>.<word>`), else the word itself, capitalised.
fn choice_label(name: &str, option: &str) -> String {
    let key = format!("rules.choice.{name}.{option}");
    match tr(&key) {
        text if text == key => {
            let mut chars = option.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
        text => text.to_string(),
    }
}

/// The value of the rule `def` in `rules`, as the menus show it.
fn shown_value(def: &RuleDef, rules: &WorldRules) -> String {
    match &def.kind {
        SettingKind::Bool(_) => {
            let on = rules.get(&def.name).unwrap_or_default();
            tr(if on { "common.on" } else { "common.off" }).to_string()
        }
        SettingKind::Enum { .. } => rules
            .get_choice(&def.name)
            .map(|word| choice_label(&def.name, word))
            .unwrap_or_default(),
        SettingKind::Range { .. } => rules
            .get_number(&def.name)
            .map(|number| number.to_string())
            .unwrap_or_default(),
    }
}

/// The rules editor: its rules, and what it shows of them. Its rows are built again when
/// `dirty`, which a caller sets once it changed the rules or the features.
#[derive(Component)]
pub struct RulesEditor {
    pub rules: WorldRules,
    /// What Reset to the experience puts back.
    pub preset: WorldRules,
    /// Whose modules off grey their rules out.
    pub features: ActiveFeatures,
    /// Every rule rather than the eight of Simple.
    pub advanced: bool,
    /// Whether the player may change them: only the host may in game.
    pub editable: bool,
    pub dirty: bool,
    /// The column of the rows.
    rows: Entity,
    font: Handle<Font>,
}

/// Triggered on the root of a rules editor when the player changed the rule `name` to `value`,
/// as `WorldRules::set_by_name` reads it. Reset to the experience triggers it for each rule it
/// changes.
#[derive(EntityEvent)]
pub struct RuleEdited {
    pub entity: Entity,
    pub name: String,
    pub value: String,
}

/// What `spawn_rules_editor` starts from.
pub struct RulesEditorSpec {
    pub rules: WorldRules,
    pub preset: WorldRules,
    pub features: ActiveFeatures,
    pub editable: bool,
}

/// The rows of a rules editor, under its column.
#[derive(Component)]
struct RuleRows;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        refresh_rules_editors.run_if(any_with_component::<RulesEditor>),
    )
    .add_systems(
        Update,
        close_rules_panel_on_escape
            .after(super::pause::toggle_pause_menu)
            .run_if(any_with_component::<RulesPanel>),
    );
}

/// Spawns a rules editor, without a parent, and returns its root, which grows to fill its
/// parent: Simple or Advanced and Reset to the experience above the rows, which scroll.
pub fn spawn_rules_editor(
    commands: &mut Commands,
    spec: RulesEditorSpec,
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
    let modes = [tr("rules.mode.simple"), tr("rules.mode.advanced")];
    let mode = spawn_segmented(
        commands,
        &Segmented {
            label: tr("rules.title"),
            options: &modes,
            selected: 0,
        },
        font.clone(),
    );
    commands.entity(mode).insert(ChildOf(toolbar)).observe(
        move |change: On<SegmentChange>, mut editors: Query<&mut RulesEditor>| {
            if let Ok(mut editor) = editors.get_mut(root) {
                editor.advanced = change.index == 1;
                editor.dirty = true;
            }
        },
    );
    commands.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(toolbar),
    ));
    if spec.editable {
        commands.spawn((
            button(
                tr("rules.reset_preset"),
                ButtonVariant::Default,
                font.clone(),
            ),
            ChildOf(toolbar),
            observe(
                move |_: On<Activate>,
                      mut editors: Query<&mut RulesEditor>,
                      mut commands: Commands| {
                    if let Ok(mut editor) = editors.get_mut(root) {
                        reset_to_preset(root, &mut editor, &mut commands);
                    }
                },
            ),
        ));
    } else {
        commands.spawn((
            Text::new(tr("rules.read_only_hint")),
            text_font(&font, theme::font_s()),
            TextColor(theme::muted()),
            ChildOf(toolbar),
        ));
    }
    let (frame, rows) = spawn_scroll_page(commands, theme::space_s());
    commands.entity(frame).insert(ChildOf(root));
    commands.entity(rows).insert(RuleRows);
    commands.entity(root).insert(RulesEditor {
        rules: spec.rules,
        preset: spec.preset,
        features: spec.features,
        advanced: false,
        editable: spec.editable,
        dirty: true,
        rows,
        font,
    });
    root
}

/// Puts the rules of `editor` back to its preset, telling its callers of each rule changed.
fn reset_to_preset(root: Entity, editor: &mut RulesEditor, commands: &mut Commands) {
    for def in rule_defs() {
        let (now, preset) = (
            editor.rules.get_by_name(&def.name),
            editor.preset.get_by_name(&def.name),
        );
        if let (Some(now), Some(preset)) = (now, preset) {
            if now != preset {
                commands.trigger(RuleEdited {
                    entity: root,
                    name: def.name.clone(),
                    value: preset,
                });
            }
        }
    }
    editor.rules = editor.preset;
    editor.dirty = true;
}

fn text_font(font: &Handle<Font>, size: f32) -> TextFont {
    TextFont {
        font: font.clone().into(),
        font_size: px(size).into(),
        ..default()
    }
}

/// Builds again the rows of the rules editors asked to.
fn refresh_rules_editors(mut editors: Query<(Entity, &mut RulesEditor)>, mut commands: Commands) {
    for (root, mut editor) in &mut editors {
        if !editor.dirty {
            continue;
        }
        editor.dirty = false;
        commands.entity(editor.rows).despawn_related::<Children>();
        let defs: Vec<RuleDef> = rule_defs()
            .into_iter()
            .filter(|def| editor.advanced || def.simple())
            .collect();
        for group in RuleGroup::ALL {
            let mut in_group = defs.iter().filter(|def| def.group == group).peekable();
            if in_group.peek().is_none() {
                continue;
            }
            commands.spawn((
                Text::new(tr(group.key())),
                text_font(&editor.font, theme::font_l()),
                TextColor(theme::accent()),
                Node {
                    margin: UiRect::top(px(theme::space_s())),
                    ..default()
                },
                ChildOf(editor.rows),
            ));
            for def in in_group {
                spawn_rule_row(&mut commands, root, &editor, def);
            }
        }
    }
}

/// Spawns the row of the rule `def` at the end of the rows of `editor`: its label, and its
/// control, or its value greyed out when it cannot change.
fn spawn_rule_row(commands: &mut Commands, root: Entity, editor: &RulesEditor, def: &RuleDef) {
    let font = &editor.font;
    let module_on = editor.features.is_enabled(&def.module);
    let usable = editor.editable && module_on;
    let label = def.label();
    if let (true, SettingKind::Range { min, max, step, .. }) = (usable, &def.kind) {
        let value = editor.rules.get_number(&def.name).unwrap_or_default() as f32;
        let parts = spawn_slider(
            commands,
            &SliderField {
                label: &label,
                value,
                scale: SliderScale {
                    min: *min as f32,
                    max: *max as f32,
                    step: *step as f32,
                    whole: true,
                    readout: |value| format!("{}", value.round() as i32),
                },
            },
            font.clone(),
        );
        commands.entity(parts.root).insert(ChildOf(editor.rows));
        let name = def.name.clone();
        commands.entity(parts.slider).observe(
            move |change: On<ValueChange<f32>>,
                  mut editors: Query<&mut RulesEditor>,
                  mut commands: Commands| {
                if !change.is_final {
                    return;
                }
                let value = change.value.round().max(0.0) as u32;
                edit_rule(root, &name, value.to_string(), &mut editors, &mut commands);
            },
        );
        return;
    }
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(editor.rows),
        ))
        .id();
    let caption = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(0),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    let color = if module_on {
        theme::text()
    } else {
        theme::muted()
    };
    commands.spawn((
        Text::new(label.clone()),
        text_font(font, theme::font_m()),
        TextColor(color),
        ChildOf(caption),
    ));
    if !module_on {
        commands.spawn((
            Text::new(tr("rules.module_disabled_hint")),
            text_font(font, theme::font_s()),
            TextColor(theme::muted()),
            ChildOf(caption),
        ));
    }
    if !usable {
        commands.spawn((
            Text::new(shown_value(def, &editor.rules)),
            text_font(font, theme::font_m()),
            TextColor(theme::muted()),
            ChildOf(row),
        ));
        return;
    }
    let name = def.name.clone();
    match &def.kind {
        SettingKind::Bool(_) => {
            let value = editor.rules.get(&def.name).unwrap_or_default();
            commands
                .spawn((switch(&label, value), ChildOf(row)))
                .observe(
                    move |change: On<SwitchChange>,
                          mut editors: Query<&mut RulesEditor>,
                          mut commands: Commands| {
                        edit_rule(
                            root,
                            &name,
                            change.value.to_string(),
                            &mut editors,
                            &mut commands,
                        );
                    },
                );
        }
        SettingKind::Enum { options, .. } => {
            let current = editor.rules.get_choice(&def.name).unwrap_or_default();
            let labels: Vec<String> = options
                .iter()
                .map(|option| choice_label(&def.name, option))
                .collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            let group = spawn_segmented(
                commands,
                &Segmented {
                    label: &label,
                    options: &labels,
                    selected: options
                        .iter()
                        .position(|option| option == current)
                        .unwrap_or_default(),
                },
                font.clone(),
            );
            let options = options.clone();
            commands.entity(group).insert(ChildOf(row)).observe(
                move |change: On<SegmentChange>,
                      mut editors: Query<&mut RulesEditor>,
                      mut commands: Commands| {
                    if let Some(option) = options.get(change.index) {
                        edit_rule(root, &name, option.clone(), &mut editors, &mut commands);
                    }
                },
            );
        }
        // a usable number is a slider, above
        SettingKind::Range { .. } => {}
    }
}

/// Sets the rule `name` of the editor `root` to `value` and tells its callers.
fn edit_rule(
    root: Entity,
    name: &str,
    value: String,
    editors: &mut Query<&mut RulesEditor>,
    commands: &mut Commands,
) {
    let Ok(mut editor) = editors.get_mut(root) else {
        return;
    };
    if let Err(err) = editor.rules.set_by_name(name, &value) {
        warn!("{err}");
        return;
    }
    commands.trigger(RuleEdited {
        entity: root,
        name: name.to_string(),
        value,
    });
}

/// The panel of the rules over the pause menu, opened by its World Rules button.
#[derive(Component)]
pub struct RulesPanel {
    /// The button that opened it, which takes the focus back.
    opener: Option<Entity>,
}

/// Opens the rules of the world over the pause menu, the focus on `opener` once it closes. The
/// host (a world of the player's) may change them: each change is sent to the server as
/// `/gamerule`, and kept in `WorldRules` meanwhile.
pub fn spawn_rules_panel(
    commands: &mut Commands,
    assets: &AssetServer,
    spec: RulesEditorSpec,
    opener: Option<Entity>,
) -> Entity {
    let font: Handle<Font> = assets.load(FONT_PATH);
    // over the pause menu (5), as the settings are
    let root = commands
        .spawn((
            RulesPanel { opener },
            UiDialog,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::bevel_lo().with_alpha(0.7)),
            Visibility::Visible,
            GlobalZIndex(6),
            TabGroup::modal(),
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
                width: px(760.0),
                max_width: percent(94),
                height: percent(86),
                ..default()
            },
            BackgroundColor(theme::panel()),
            raised_bevel(),
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        Text::new(tr("rules.title")),
        text_font(&font, theme::font_xl()),
        TextColor(theme::text()),
        ChildOf(panel),
    ));
    let editor = spawn_rules_editor(commands, spec, font.clone());
    commands
        .entity(editor)
        .insert(ChildOf(panel))
        .observe(send_edited_rule);
    let back = commands
        .spawn((
            button(tr("common.back"), ButtonVariant::Default, font),
            AutoFocus,
            ChildOf(panel),
            observe(
                move |_: On<Activate>,
                      panels: Query<&RulesPanel>,
                      mut focus: ResMut<InputFocus>,
                      mut commands: Commands| {
                    close_rules_panel(root, &panels, &mut focus, &mut commands);
                },
            ),
        ))
        .id();
    keep_focus_inside(commands, root, Some(back));
    root
}

/// Sends a rule changed in the panel of the pause menu to the server, and keeps it meanwhile.
fn send_edited_rule(
    edited: On<RuleEdited>,
    mut client: ResMut<RenetClient>,
    rules: Option<ResMut<WorldRules>>,
) {
    client.send_game_message(ClientToServerMessage::ChatMessage(ChatMessageRequest {
        content: format!("/gamerule {} {}", edited.name, edited.value),
    }));
    if let Some(mut rules) = rules {
        if let Err(err) = rules.set_by_name(&edited.name, &edited.value) {
            warn!("{err}");
        }
    }
}

/// Closes the panel of the rules, the focus back on its opener.
fn close_rules_panel(
    root: Entity,
    panels: &Query<&RulesPanel>,
    focus: &mut InputFocus,
    commands: &mut Commands,
) {
    let Ok(panel) = panels.get(root) else {
        return;
    };
    if let Some(opener) = panel.opener {
        focus.set(opener, FocusCause::Navigated);
    }
    commands.entity(root).despawn();
}

/// Escape closes the panel of the rules, not the pause menu beneath it: the pause menu stands
/// down while the panel is there (`toggle_pause_menu`), and this runs after it.
fn close_rules_panel_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    roots: Query<Entity, With<RulesPanel>>,
    panels: Query<&RulesPanel>,
    mut focus: ResMut<InputFocus>,
    mut visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    if !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    for root in &roots {
        close_rules_panel(root, &panels, &mut focus, &mut commands);
        visible.0 = true;
    }
}

#[cfg(test)]
mod tests {
    use shared::world::CombatStyle;

    use super::*;

    #[test]
    fn every_rule_has_a_row_and_simple_shows_eight() {
        let defs = rule_defs();
        for name in WorldRules::NAMES
            .iter()
            .chain(&WorldRules::NUMBER_NAMES)
            .chain(&WorldRules::CHOICE_NAMES)
        {
            assert_eq!(
                defs.iter().filter(|def| def.name == *name).count(),
                1,
                "{name}"
            );
        }
        let total = WorldRules::NAMES.len()
            + WorldRules::NUMBER_NAMES.len()
            + WorldRules::CHOICE_NAMES.len();
        assert_eq!(defs.len(), total);
        assert_eq!(defs.iter().filter(|def| def.simple()).count(), 8);
    }

    #[test]
    fn the_rules_are_grouped_by_what_they_are_about() {
        let group = |name: &str| {
            rule_defs()
                .into_iter()
                .find(|def| def.name == name)
                .map(|def| def.group)
        };
        assert_eq!(group("hunger"), Some(RuleGroup::Survival));
        assert_eq!(group("weather"), Some(RuleGroup::World));
        assert_eq!(group("combat"), Some(RuleGroup::Combat));
        assert_eq!(group("gliding"), Some(RuleGroup::Mobility));
        assert_eq!(group("rift_pearl_damage"), Some(RuleGroup::Mobility));
        assert_eq!(group("blinking"), Some(RuleGroup::Magic));
        assert_eq!(group("blast_breaking"), Some(RuleGroup::Other));
    }

    #[test]
    fn a_word_without_a_text_is_shown_capitalised() {
        assert_eq!(choice_label("combat", "classic"), "Classic");
        let mut rules = WorldRules::default();
        rules.set_by_name("combat", "classic").unwrap();
        assert_eq!(rules.combat, CombatStyle::Classic);
    }
}
