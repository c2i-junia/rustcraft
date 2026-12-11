//! The blueprints of the Architect mode: the player's own library, one file per blueprint in the
//! folder `blueprints` of the game folder (`<name>.ron`, the text of a saved map), which follows
//! the player from world to world, solo or on a server.
//!
//! Alt+P opens it. Its name field saves the selection: the server writes the blueprint from the
//! world (`EditOrder::SaveBlueprint`) and sends its text back, which `keep` writes. Place sends a
//! blueprint to the server in parts (`blueprint_parts`, one a frame through `Outbox`), which makes
//! it the clipboard, and the mode pastes it. Delete asks first.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use bevy_renet::RenetClient;
use shared::features::FeatureCodec;
use shared::messages::ClientToServerMessage;
use shared::world::world_edit::{
    blueprint_parts, is_blueprint_name, EditBox, EditOrder, BLUEPRINT_NAME_CHARS,
    MAX_BLUEPRINT_BYTES,
};
use shared::GameFolderPaths;

use super::view::size_words;
use super::Architect;
use crate::i18n::{tr, trf};
use crate::network::SendGameMessageExtension;
use crate::state::GameState;
use crate::storage;
use crate::ui::assets::{load_font, FONT_PATH};
use crate::ui::hud::UiDialog;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::dialog::{
    apply_form_check, close_dialog, dismiss_dialog, set_dialog_width, spawn_dialog,
    spawn_form_dialog, CloseRequest, Dialog, DialogClosed, DialogSubmit, FormChanged,
};
use crate::ui::widgets::hints::Hint;
use crate::ui::widgets::list::{spawn_scroll_list, WheelStep};
use crate::ui::widgets::text_field::{spawn_text_field, value_of, TextField};
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// The folder of the blueprints in the game folder.
pub const BLUEPRINTS_FOLDER: &str = "blueprints";
/// The height of the list of the library, past which it scrolls.
const LIST_HEIGHT: f32 = 240.0;
/// The width of the library: a long path of the folder wraps rather than widens it.
const LIBRARY_WIDTH: f32 = 640.0;

/// The folder of the blueprints of the game folder `paths`.
pub fn folder(paths: &GameFolderPaths) -> PathBuf {
    paths.game_folder_path.join(BLUEPRINTS_FOLDER)
}

fn file_of(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.ron"))
}

/// A blueprint of the library: its name, and its size, unless its file cannot be read as one.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub size: Option<IVec3>,
}

/// The blueprints of `folder`, by name whatever the case: its files `<name>.ron` whose name may
/// name a blueprint.
pub fn list(folder: &Path) -> Vec<Entry> {
    let mut entries: Vec<Entry> = storage::files_in(folder)
        .into_iter()
        .filter_map(|file| {
            let name = file.strip_suffix(".ron")?;
            is_blueprint_name(name).then(|| name.to_string())
        })
        .map(|name| {
            let size = read(folder, &name).ok().and_then(|text| size_in(&text));
            Entry { name, size }
        })
        .collect();
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    entries
}

/// The size of the box a blueprint's text holds, `size: (x, y, z)`, if it says one.
pub fn size_in(text: &str) -> Option<IVec3> {
    let rest = text[text.find("size:")? + "size:".len()..].trim_start();
    let inside = rest.strip_prefix('(')?;
    let inside = &inside[..inside.find(')')?];
    let mut numbers = inside.split(',').map(|n| n.trim().parse::<i32>().ok());
    let size = IVec3::new(numbers.next()??, numbers.next()??, numbers.next()??);
    (numbers.next().is_none() && size.cmpge(IVec3::ONE).all()).then_some(size)
}

/// Keeps `text` as the blueprint `name` of `folder`, in place of the one of that name.
pub fn keep(folder: &Path, name: &str, text: &str) -> io::Result<()> {
    storage::create_dir_all(folder)?;
    storage::write_atomically(&file_of(folder, name), text.as_bytes(), false)
}

/// The text of the blueprint `name` of `folder`.
pub fn read(folder: &Path, name: &str) -> io::Result<String> {
    storage::read_to_string(&file_of(folder, name))
}

fn delete(folder: &Path, name: &str) -> io::Result<()> {
    storage::remove_file(&file_of(folder, name))
}

/// The orders of the library waiting to be sent, one a frame: the parts of a blueprint would
/// otherwise hold back the player's other messages until the last one left.
#[derive(Resource, Default)]
pub struct Outbox(pub VecDeque<EditOrder>);

/// The open library: its name field, the names of its blueprints, and the selection it saves.
#[derive(Component)]
pub(crate) struct Library {
    input: Entity,
    names: Vec<String>,
    selection: Option<EditBox>,
}

/// A line of the list, for its blueprint.
#[derive(Component)]
struct BlueprintRow;

const LIBRARY_HINTS: [Hint; 3] = [
    Hint {
        keys: "Enter",
        action: "Save",
    },
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "Esc",
        action: "Close",
    },
];

pub fn library_plugin(app: &mut App) {
    app.init_resource::<Outbox>()
        .add_systems(
            Update,
            (open_library, send_outbox).run_if(in_state(GameState::Game)),
        )
        .add_systems(OnExit(GameState::Game), |mut outbox: ResMut<Outbox>| {
            outbox.0.clear();
        });
}

/// Sends the next order of the library.
fn send_outbox(mut outbox: ResMut<Outbox>, client: Option<ResMut<RenetClient>>) {
    let Some(mut client) = client else {
        return;
    };
    let Some(order) = outbox.0.pop_front() else {
        return;
    };
    match order.encode() {
        Ok(msg) => client.send_game_message(ClientToServerMessage::Feature(msg)),
        Err(err) => error!("{err}"),
    }
}

fn text_line(text: impl Into<String>, font: &Handle<Font>, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_s()).into(),
            ..default()
        },
        TextColor(color),
    )
}

/// Opens the library asked for by Alt+P, unless it is open.
fn open_library(
    mut architect: ResMut<Architect>,
    open: Query<(), With<Library>>,
    paths: Res<GameFolderPaths>,
    assets: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    if !std::mem::take(&mut architect.library) || !open.is_empty() {
        return;
    }
    let folder = folder(&paths);
    let entries = list(&folder);
    let font: Handle<Font> = assets.load(FONT_PATH);
    let field = spawn_text_field(
        &mut commands,
        &TextField {
            label: tr("world_edit.blueprints.name"),
            placeholder: "",
            max_characters: Some(BLUEPRINT_NAME_CHARS),
            font: font.clone(),
            font_size: theme::font_m(),
            reserve_error: true,
        },
    );
    let body = if cfg!(target_arch = "wasm32") {
        tr("world_edit.blueprints.in_browser").to_string()
    } else {
        trf(
            "world_edit.blueprints.folder",
            &[("path", &folder.display())],
        )
    };
    let dialog = Dialog {
        title: tr("world_edit.blueprints.title"),
        body: &body,
        actions: &[
            (tr("world_edit.blueprints.close"), ButtonVariant::Default),
            (tr("world_edit.blueprints.save"), ButtonVariant::Primary),
        ],
        focused: 0,
    };
    let parts = spawn_form_dialog(
        &mut commands,
        &dialog,
        &[(tr("world_edit.blueprints.name"), field)],
        &LIBRARY_HINTS,
        font.clone(),
        &focus,
    );
    let root = parts.root;
    set_dialog_width(&mut commands, root, LIBRARY_WIDTH);
    let selection = architect.selection;
    if let Some(form) = parts.form {
        let selection_line = match selection {
            Some(area) => trf(
                "world_edit.blueprints.selection",
                &[
                    ("size", &size_words(area.size())),
                    ("count", &area.volume()),
                ],
            ),
            None => tr("world_edit.blueprints.no_selection").to_string(),
        };
        commands.spawn((
            text_line(selection_line, &font, theme::muted()),
            ChildOf(form),
        ));
        spawn_list(&mut commands, form, root, &folder, &entries, &font);
    }
    commands
        .entity(root)
        .insert((
            Library {
                input: field.input,
                names: entries.into_iter().map(|entry| entry.name).collect(),
                selection,
            },
            UiDialog,
            Visibility::Visible,
            DespawnOnExit(GameState::Game),
        ))
        .observe(check_name)
        .observe(save_on_submit);
}

/// The list of the blueprints of `folder` under the form `form` of the library `root`: each
/// with its size, Place and Delete.
fn spawn_list(
    commands: &mut Commands,
    form: Entity,
    root: Entity,
    folder: &Path,
    entries: &[Entry],
    font: &Handle<Font>,
) {
    if entries.is_empty() {
        commands.spawn((
            text_line(tr("world_edit.blueprints.empty"), font, theme::muted()),
            ChildOf(form),
        ));
        return;
    }
    let holder = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                max_height: px(LIST_HEIGHT),
                margin: UiRect::top(px(theme::space_s())),
                ..default()
            },
            ChildOf(form),
        ))
        .id();
    let scroll = spawn_scroll_list(commands, WheelStep::Item);
    commands.entity(scroll.frame).insert(ChildOf(holder));
    for entry in entries {
        let row = commands
            .spawn((
                BlueprintRow,
                Name::new(entry.name.clone()),
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(theme::space_s()),
                    padding: UiRect::all(px(theme::space_xs())),
                    ..default()
                },
                ChildOf(scroll.list),
            ))
            .id();
        commands.spawn((
            text_line(entry.name.clone(), font, theme::text()),
            Node {
                flex_grow: 1.0,
                ..default()
            },
            ChildOf(row),
        ));
        let size = match entry.size {
            Some(size) => size_words(size),
            None => tr("world_edit.blueprints.unreadable").to_string(),
        };
        commands.spawn((text_line(size, font, theme::muted()), ChildOf(row)));
        let (name, at) = (entry.name.clone(), folder.to_path_buf());
        commands
            .spawn((
                button(
                    tr("world_edit.blueprints.place"),
                    ButtonVariant::Primary,
                    font.clone(),
                ),
                ChildOf(row),
            ))
            .observe(
                move |_: On<Activate>,
                      mut outbox: ResMut<Outbox>,
                      assets: Res<AssetServer>,
                      mut commands: Commands| {
                    let told = match read(&at, &name) {
                        Ok(text) if text.len() > MAX_BLUEPRINT_BYTES => {
                            Some(trf("world_edit.blueprints.too_large", &[("name", &name)]))
                        }
                        Ok(text) => {
                            outbox.0.extend(blueprint_parts(&name, &text));
                            None
                        }
                        Err(error) => Some(trf(
                            "world_edit.blueprints.not_read",
                            &[("name", &name), ("error", &error)],
                        )),
                    };
                    if let Some(words) = told {
                        show_toast(&mut commands, &words, ToastKind::Error, load_font(&assets));
                    }
                    dismiss_dialog(&mut commands, root);
                },
            );
        let (name, at) = (entry.name.clone(), folder.to_path_buf());
        commands
            .spawn((
                button(
                    tr("world_edit.blueprints.delete"),
                    ButtonVariant::Danger,
                    font.clone(),
                ),
                ChildOf(row),
            ))
            .observe(
                move |_: On<Activate>,
                      assets: Res<AssetServer>,
                      focus: Res<InputFocus>,
                      mut commands: Commands| {
                    ask_to_delete(&mut commands, &assets, &focus, &at, &name, row);
                },
            );
    }
}

/// Asks before deleting the blueprint `name` of `folder`; once deleted, its `row` goes.
fn ask_to_delete(
    commands: &mut Commands,
    assets: &AssetServer,
    focus: &InputFocus,
    folder: &Path,
    name: &str,
    row: Entity,
) {
    let title = trf("world_edit.blueprints.delete_title", &[("name", &name)]);
    let dialog = Dialog {
        title: &title,
        body: tr("world_edit.blueprints.delete_body"),
        actions: &[
            (tr("common.cancel"), ButtonVariant::Default),
            (tr("world_edit.blueprints.delete"), ButtonVariant::Danger),
        ],
        focused: 0,
    };
    let root = spawn_dialog(commands, &dialog, assets.load(FONT_PATH), focus);
    let (name, folder) = (name.to_string(), folder.to_path_buf());
    commands
        .entity(root)
        .insert((
            UiDialog,
            Visibility::Visible,
            DespawnOnExit(GameState::Game),
        ))
        .observe(
            move |closed: On<DialogClosed>,
                  mut libraries: Query<&mut Library>,
                  assets: Res<AssetServer>,
                  mut commands: Commands| {
                if closed.action != Some(1) {
                    return;
                }
                match delete(&folder, &name) {
                    Ok(()) => {
                        if let Ok(mut row) = commands.get_entity(row) {
                            row.despawn();
                        }
                        for mut library in &mut libraries {
                            library.names.retain(|kept| *kept != name);
                        }
                    }
                    Err(error) => {
                        let words = trf(
                            "world_edit.blueprints.not_deleted",
                            &[("name", &name), ("error", &error)],
                        );
                        show_toast(&mut commands, &words, ToastKind::Error, load_font(&assets));
                    }
                }
            },
        );
}

/// What the name typed says: nothing to save without a selection or a name, a name that is no
/// file name, or one that replaces a blueprint.
fn name_check(name: &str, names: &[String], selection: bool) -> (Option<&'static str>, bool) {
    if name.is_empty() {
        return (None, false);
    }
    if !is_blueprint_name(name) {
        return (Some(tr("world_edit.blueprints.bad_name")), false);
    }
    let replaces = names.iter().any(|kept| kept == name);
    (
        replaces.then(|| tr("world_edit.blueprints.replaces")),
        selection,
    )
}

fn check_name(changed: On<FormChanged>, libraries: Query<&Library>, mut commands: Commands) {
    let Ok(library) = libraries.get(changed.entity) else {
        return;
    };
    let name = changed.values.first().map_or("", |value| value.trim());
    let (error, submittable) = name_check(name, &library.names, library.selection.is_some());
    apply_form_check(&mut commands, changed.entity, vec![error], submittable);
}

/// Asks the server for the blueprint of the selection under the name typed, which `keep` writes
/// when it comes, then closes the library.
fn save_on_submit(
    submit: On<DialogSubmit>,
    libraries: Query<&Library, Without<CloseRequest>>,
    texts: Query<&bevy::text::EditableText>,
    mut architect: ResMut<Architect>,
    mut outbox: ResMut<Outbox>,
    mut commands: Commands,
) {
    let root = submit.entity;
    let Ok(library) = libraries.get(root) else {
        return;
    };
    let name = value_of(&texts, library.input).trim().to_string();
    let Some(area) = library.selection.filter(|_| is_blueprint_name(&name)) else {
        return;
    };
    architect.saving.push(name.clone());
    outbox.0.push_back(EditOrder::SaveBlueprint { name, area });
    close_dialog(&mut commands, root, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_of_a_blueprint_is_read_from_its_text_or_not_at_all() {
        let text = "// a comment\n(\n    version: 1,\n    size: (12, 20, 3),\n    cells: [],\n)";
        assert_eq!(size_in(text), Some(IVec3::new(12, 20, 3)));
        for wrong in [
            "",
            "(size: (1, 2))",
            "(size: (1, 2, 0))",
            "(size: (a, 2, 3))",
            "(size: 4)",
        ] {
            assert_eq!(size_in(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_library_lists_its_blueprints_by_name_and_keeps_what_it_is_given() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(BLUEPRINTS_FOLDER);
        assert!(list(&folder).is_empty());
        keep(&folder, "tour", "(version: 1, size: (2, 3, 4))").unwrap();
        keep(&folder, "Arche", "(version: 1, size: (1, 1, 1))").unwrap();
        storage::write(&folder.join("Abîmé.ron"), "not a blueprint").unwrap();
        storage::write(&folder.join("notes.txt"), "(size: (1, 1, 1))").unwrap();
        storage::write(&folder.join(".cache.ron"), "(size: (1, 1, 1))").unwrap();
        let listed = list(&folder);
        let names: Vec<&str> = listed.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["Abîmé", "Arche", "tour"]);
        assert_eq!(listed[0].size, None);
        assert_eq!(listed[2].size, Some(IVec3::new(2, 3, 4)));

        keep(&folder, "tour", "(version: 1, size: (5, 5, 5))").unwrap();
        assert_eq!(
            read(&folder, "tour").unwrap(),
            "(version: 1, size: (5, 5, 5))"
        );
        delete(&folder, "tour").unwrap();
        assert!(read(&folder, "tour").is_err());
    }

    #[test]
    fn a_name_is_saved_only_with_a_selection_and_its_replacement_is_told() {
        let names = vec!["Tour".to_string()];
        assert_eq!(name_check("", &names, true), (None, false));
        assert!(matches!(name_check("a/b", &names, true), (Some(_), false)));
        assert_eq!(name_check("Pont", &names, true), (None, true));
        assert_eq!(name_check("Pont", &names, false), (None, false));
        assert!(matches!(name_check("Tour", &names, true), (Some(_), true)));
    }
}
