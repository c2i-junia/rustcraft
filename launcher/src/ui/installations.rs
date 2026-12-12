//! The Installations tab: a toolbar (search, order, the channels shown, a new installation),
//! the installations as rows, and the full-page form that makes or changes one.

use egui::{pos2, vec2, Align2, Rect, RichText, Sense, Ui, UiBuilder};

use super::{
    shell::GUTTER,
    theme::{self, c},
    widgets::{self, Button, Tone},
    App, Dialog, Sort, Tab,
};
use crate::{
    config::{BlockIcon, Installation, Track, WorldPolicy, Worlds},
    i18n::{self, fill},
    index::Channel,
    install::Stage,
};

/// The installations the list shows: those whose name holds `query` (any case), of the
/// channels ticked, in the order asked. Never played ones come last when sorted by last played.
pub fn visible<'a>(
    installations: &'a [Installation],
    query: &str,
    sort: Sort,
    stable: bool,
    nightly: bool,
) -> Vec<&'a Installation> {
    let query = query.trim().to_lowercase();
    let mut list: Vec<&Installation> = installations
        .iter()
        .filter(|i| query.is_empty() || i.name.to_lowercase().contains(&query))
        .filter(|i| if i.is_nightly() { nightly } else { stable })
        .collect();
    match sort {
        Sort::LastPlayed => list.sort_by_key(|i| std::cmp::Reverse(i.last_played)),
        Sort::Name => list.sort_by_key(|i| i.name.to_lowercase()),
    }
    list
}

pub fn tab(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = app.t;
    let inner = Rect::from_min_max(
        pos2(rect.left() + GUTTER, rect.top() + 20.0),
        pos2(rect.right() - GUTTER, rect.bottom() - 16.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        toolbar(app, ui);
        ui.add_space(14.0);
        let list = visible(
            &app.config.installations,
            &app.search,
            app.sort,
            app.list_stable,
            app.list_nightly,
        )
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
        let footer = 28.0;
        let height = (ui.available_height() - footer).max(80.0);
        let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(card, 0.0, c::SURFACE);
        painter.rect_stroke(
            card,
            0.0,
            egui::Stroke::new(2.0, c::LINE),
            egui::StrokeKind::Inside,
        );
        let inside = card.shrink(2.0);
        ui.scope_builder(UiBuilder::new().max_rect(inside), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("installations")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (n, installation) in list.iter().enumerate() {
                        row(app, ui, installation, n + 1 < list.len());
                    }
                    if list.is_empty() {
                        ui.add_space(28.0);
                        ui.vertical_centered(|ui| ui.label(theme::muted(t.no_installation_found)));
                    }
                });
        });
        let disk: u64 = app
            .installed
            .iter()
            .map(|v| crate::install::size_of(&app.layout.version(v)))
            .sum();
        ui.add_space(8.0);
        ui.label(theme::faint(fill(
            t.versions_on_disk,
            &[
                &app.installed.len().to_string(),
                &theme::size(disk, app.french()),
            ],
        )));
    });
}

fn toolbar(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    // One row when the window is wide enough, else the order and the channels under the search
    let wide = ui.available_width() >= 840.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        widgets::field(ui, &mut app.search, t.search_installations, 220.0);
        if wide {
            ui.add_space(8.0);
            order_and_channels(app, ui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Button::primary(t.new_installation)).clicked() {
                app.form = Some(Draft::new(app));
            }
        });
    });
    if !wide {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            order_and_channels(app, ui);
        });
    }
}

/// The order of the list, and the channels it shows.
fn order_and_channels(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    ui.label(theme::muted(t.sort_by));
    let current = match app.sort {
        Sort::LastPlayed => t.sort_last_played,
        Sort::Name => t.sort_name,
    };
    let sort = ui.add(Button::new(format!("{current}  ▾")).small());
    egui::Popup::menu(&sort)
        .frame(widgets::menu_frame())
        .show(|ui| {
            for (choice, label) in [
                (Sort::LastPlayed, t.sort_last_played),
                (Sort::Name, t.sort_name),
            ] {
                if widgets::menu_item(ui, label, false).clicked() {
                    app.sort = choice;
                }
            }
        });
    ui.add_space(8.0);
    widgets::check(ui, &mut app.list_stable, t.channel_stable);
    widgets::check(ui, &mut app.list_nightly, t.channel_nightly);
}

/// The line under an installation's name: the version it runs and when it was played, or how
/// far its download is.
fn state_line(app: &App, installation: &Installation) -> String {
    let t = app.t;
    let version = app.version_of(&installation.id);
    if let Some(download) = version.as_deref().and_then(|v| app.download_of(v)) {
        let state = match download.progress.stage() {
            Stage::Verifying => t.stage_verify.to_string(),
            Stage::Unpacking => t.stage_unpack.to_string(),
            _ => fill(
                t.downloading_percent,
                &[&format!("{:.0}", download.progress.fraction() * 100.0)],
            ),
        };
        return format!("{} · {state}", version.unwrap_or_default());
    }
    let played = installation
        .last_played
        .map(|at| fill(t.last_played, &[&i18n::ago(t, at)]))
        .unwrap_or_else(|| t.never_played.into());
    match version {
        Some(version) => format!("{version} · {played}"),
        None => format!("{} · {played}", t.no_version_yet),
    }
}

fn row(app: &mut App, ui: &mut Ui, installation: &Installation, line_under: bool) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 68.0), Sense::hover());
    let painter = ui.painter().clone();
    if response.contains_pointer() {
        painter.rect_filled(rect, 0.0, theme::alpha(c::SURFACE_2, 0.7));
    }
    if line_under {
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - 1.0), rect.max),
            0.0,
            c::LINE_SOFT,
        );
    }
    let icon = Rect::from_min_size(
        pos2(rect.left() + 14.0, rect.center().y - 22.0),
        vec2(44.0, 44.0),
    );
    widgets::slot(&painter, icon, installation.icon());
    let buttons = 3.0 * 36.0 + 2.0 * 8.0 + 60.0;
    let text = Rect::from_min_max(
        pos2(icon.right() + 14.0, rect.top()),
        pos2(rect.right() - buttons - 24.0, rect.bottom()),
    );
    ui.scope_builder(
        UiBuilder::new().max_rect(Rect::from_min_max(
            pos2(text.left(), rect.top() + 13.0),
            pos2(text.right(), rect.top() + 34.0),
        )),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.scope(|ui| {
                    // Room for the pill after the name
                    ui.set_max_width((ui.available_width() - 130.0).max(60.0));
                    ui.add(
                        egui::Label::new(
                            RichText::new(&installation.name)
                                .font(theme::medium_font(15.0))
                                .color(c::FG_STRONG),
                        )
                        .truncate(),
                    );
                });
                let (label, tone) = match &installation.track {
                    Track::Official => (t.channel_official, Tone::Info),
                    _ if installation.is_nightly() => (t.channel_nightly, Tone::Mode),
                    _ => (t.channel_stable, Tone::Ok),
                };
                widgets::pill(ui, label, tone);
            });
        },
    );
    painter.with_clip_rect(text).text(
        pos2(text.left(), rect.top() + 40.0),
        Align2::LEFT_TOP,
        state_line(app, installation),
        theme::body_font(13.0),
        c::MUTED,
    );

    let running = app.game_of(&installation.id).is_some();
    let right = rect.right() - 14.0;
    let more_rect =
        Rect::from_min_size(pos2(right - 36.0, rect.center().y - 18.0), vec2(36.0, 36.0));
    let folder_rect = more_rect.translate(vec2(-44.0, 0.0));
    let play_rect = Rect::from_min_max(
        pos2(folder_rect.left() - 8.0 - 96.0, folder_rect.top()),
        pos2(folder_rect.left() - 8.0, folder_rect.bottom()),
    );
    let play = ui.put(
        play_rect,
        Button::primary(if running {
            t.playing_short
        } else {
            t.play_short
        })
        .min_size(play_rect.size()),
    );
    if play.clicked() && !running {
        app.play(&ctx, &installation.id);
    }
    let folder = app.config.game_folder(&app.layout, installation);
    let open = ui.put(folder_rect, |ui: &mut Ui| {
        widgets::glyph_button(ui, Some(&widgets::GLYPH_FOLDER), "", t.open_folder)
    });
    if open.clicked() {
        let _ = std::fs::create_dir_all(&folder);
        let _ = open::that(&folder);
    }
    let more = ui.put(more_rect, |ui: &mut Ui| {
        widgets::glyph_button(ui, None, "…", t.more_actions)
    });
    egui::Popup::menu(&more)
        .frame(widgets::menu_frame())
        .show(|ui| {
            ui.set_min_width(180.0);
            if widgets::menu_item(ui, t.edit, false).clicked() {
                app.form = Some(Draft::edit(app, installation));
            }
            if widgets::menu_item(ui, t.duplicate, false).clicked() {
                duplicate(app, installation);
            }
            if app.config.installations.len() > 1
                && widgets::menu_item(ui, t.delete, true).clicked()
            {
                app.dialog = Some(Dialog::Delete(super::dialogs::Delete {
                    id: installation.id.clone(),
                    worlds_too: false,
                }));
            }
        });
}

fn duplicate(app: &mut App, installation: &Installation) {
    let mut copy = installation.clone();
    copy.name = fill(app.t.copy_of, &[&installation.name]);
    copy.id = app.config.new_id(&copy.name);
    copy.last_played = None;
    // The copy plays the same worlds rather than an empty folder
    if copy.worlds == Worlds::Own {
        copy.worlds = Worlds::SharedWith(installation.id.clone());
    }
    app.config.installations.push(copy);
    app.save();
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrackKind {
    Stable,
    Nightly,
    Official,
    Fixed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WorldsKind {
    Own,
    CopyFromGame,
    Share,
    Default,
}

/// An installation being made or changed.
pub struct Draft {
    /// The id of the installation changed, `None` for a new one.
    pub editing: Option<String>,
    pub name: String,
    pub icon: BlockIcon,
    pub track: TrackKind,
    pub fixed: String,
    pub worlds: WorldsKind,
    pub share_with: String,
    pub args: String,
    pub policy: WorldPolicy,
    /// Whether the further options are open.
    pub more: bool,
}

impl Draft {
    pub fn new(app: &App) -> Self {
        Self {
            editing: None,
            name: app.t.new_installation_name.into(),
            icon: BlockIcon::Planks,
            track: TrackKind::Stable,
            fixed: app
                .builds()
                .iter()
                .find(|b| b.file().is_some())
                .map(|b| b.version.clone())
                .unwrap_or_default(),
            worlds: WorldsKind::Own,
            share_with: app
                .config
                .installations
                .first()
                .map(|i| i.id.clone())
                .unwrap_or_default(),
            args: String::new(),
            policy: WorldPolicy::Ask,
            more: false,
        }
    }

    pub fn edit(app: &App, installation: &Installation) -> Self {
        let mut draft = Self::new(app);
        draft.editing = Some(installation.id.clone());
        draft.name = installation.name.clone();
        draft.icon = installation.icon();
        draft.track = match &installation.track {
            Track::Stable => TrackKind::Stable,
            Track::Nightly => TrackKind::Nightly,
            Track::Fixed(v) => {
                draft.fixed = v.clone();
                TrackKind::Fixed
            }
            Track::Official => TrackKind::Official,
        };
        draft.worlds = match &installation.worlds {
            Worlds::Own => WorldsKind::Own,
            Worlds::Default => WorldsKind::Default,
            Worlds::SharedWith(other) => {
                draft.share_with = other.clone();
                WorldsKind::Share
            }
        };
        draft.args = installation.args.clone();
        draft.policy = installation.world_policy;
        draft.more = !draft.args.is_empty() || draft.policy != WorldPolicy::Ask;
        draft
    }

    pub fn track(&self) -> Track {
        match self.track {
            TrackKind::Stable => Track::Stable,
            TrackKind::Nightly => Track::Nightly,
            TrackKind::Fixed => Track::Fixed(self.fixed.clone()),
            TrackKind::Official => Track::Official,
        }
    }

    pub fn valid(&self) -> bool {
        !self.name.trim().is_empty() && (self.track != TrackKind::Fixed || !self.fixed.is_empty())
    }
}

/// What the form does once the buttons at its foot are read.
enum Outcome {
    Keep,
    Cancel,
    Save,
    Delete,
}

/// The full-page form of an installation.
pub fn form(app: &mut App, ui: &mut Ui) {
    let Some(mut draft) = app.form.take() else {
        return;
    };
    let t = app.t;
    ui.label(theme::heading(if draft.editing.is_some() {
        t.edit_installation
    } else {
        t.new_installation
    }));
    ui.add_space(18.0);
    let mut outcome = Outcome::Keep;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 32.0;
        ui.vertical(|ui| {
            ui.set_width(200.0);
            icon_picker(app, ui, &mut draft);
        });
        ui.vertical(|ui| {
            ui.set_max_width(560.0_f32.min(ui.available_width()));
            fields(app, ui, &mut draft);
            ui.add_space(20.0);
            outcome = foot(app, ui, &draft);
        });
    });
    match outcome {
        Outcome::Keep => app.form = Some(draft),
        Outcome::Cancel => {}
        Outcome::Save => {
            let ctx = ui.ctx().clone();
            apply(app, &ctx, &draft);
        }
        Outcome::Delete => {
            if let Some(id) = draft.editing.clone() {
                app.dialog = Some(Dialog::Delete(super::dialogs::Delete {
                    id,
                    worlds_too: false,
                }));
            }
            app.form = Some(draft);
        }
    }
}

fn icon_picker(app: &App, ui: &mut Ui, draft: &mut Draft) {
    let t = app.t;
    let (big, _) = ui.allocate_exact_size(vec2(112.0, 112.0), Sense::hover());
    widgets::slot(ui.painter(), big, draft.icon);
    ui.add_space(12.0);
    widgets::label(ui, t.icon);
    let cell = 36.0;
    let gap = 6.0;
    let per_row = 5;
    for row in BlockIcon::ALL.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for icon in row {
                let (rect, response) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::RadioButton,
                        true,
                        draft.icon == *icon,
                        format!("{icon:?}"),
                    )
                });
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, c::INSET);
                widgets::paint_icon(painter, rect.shrink(8.0), *icon);
                let border = if draft.icon == *icon {
                    c::ACCENT
                } else if response.hovered() {
                    c::FG_2
                } else {
                    c::LINE
                };
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(2.0, border),
                    egui::StrokeKind::Inside,
                );
                if response.clicked() {
                    draft.icon = *icon;
                }
            }
        });
        ui.add_space(gap - ui.spacing().item_spacing.y);
    }
}

fn fields(app: &mut App, ui: &mut Ui, draft: &mut Draft) {
    let t = app.t;
    let width = ui.available_width();
    widgets::label(ui, t.name);
    widgets::field(ui, &mut draft.name, t.new_installation_name, width);
    ui.add_space(12.0);

    widgets::label(ui, t.version);
    let latest = |channel| {
        app.index
            .as_ref()
            .and_then(|i| i.latest(channel))
            .map(|b| b.version.clone())
            .unwrap_or_else(|| "…".into())
    };
    let mut choices = vec![(
        TrackKind::Stable,
        fill(t.latest_stable, &[&latest(Channel::Stable)]),
    )];
    if app.config.settings.show_nightly || draft.track == TrackKind::Nightly {
        choices.push((
            TrackKind::Nightly,
            fill(t.latest_nightly, &[&latest(Channel::Nightly)]),
        ));
    }
    choices.push((
        TrackKind::Official,
        fill(t.official_version, &[&official_build(app)]),
    ));
    choices.push((TrackKind::Fixed, t.fixed_version.to_string()));
    for (kind, label) in choices {
        if widgets::radio(ui, draft.track == kind, &label).clicked() {
            draft.track = kind;
        }
    }
    if draft.track == TrackKind::Fixed {
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            fixed_picker(app, ui, draft);
        });
    }
    ui.add_space(12.0);

    widgets::label(ui, t.game_folder);
    let others: Vec<(String, String)> = app
        .config
        .installations
        .iter()
        .filter(|i| Some(&i.id) != draft.editing.as_ref())
        .map(|i| (i.id.clone(), i.name.clone()))
        .collect();
    let mut worlds = vec![(WorldsKind::Own, t.folder_own)];
    if draft.editing.is_none() {
        worlds.push((WorldsKind::CopyFromGame, t.folder_copy));
    }
    if !others.is_empty() {
        worlds.push((WorldsKind::Share, t.folder_share));
    }
    worlds.push((WorldsKind::Default, t.folder_default));
    for (kind, label) in worlds {
        if widgets::radio(ui, draft.worlds == kind, label).clicked() {
            draft.worlds = kind;
        }
        if kind == WorldsKind::Share && draft.worlds == WorldsKind::Share {
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                let current = others
                    .iter()
                    .find(|(id, _)| *id == draft.share_with)
                    .or(others.first())
                    .cloned()
                    .unwrap_or_default();
                draft.share_with = current.0.clone();
                let button = ui.add(Button::new(format!("{}  ▾", current.1)).small());
                egui::Popup::menu(&button)
                    .frame(widgets::menu_frame())
                    .show(|ui| {
                        for (id, name) in &others {
                            if widgets::menu_item(ui, name, false).clicked() {
                                draft.share_with = id.clone();
                            }
                        }
                    });
            });
        }
    }
    let folder = app.config.game_folder(
        &app.layout,
        &Installation {
            id: draft
                .editing
                .clone()
                .unwrap_or_else(|| app.config.new_id(&draft.name)),
            name: String::new(),
            icon: None,
            track: Track::Stable,
            worlds: worlds_of(draft),
            last_played: None,
            last_version: None,
            args: String::new(),
            world_policy: WorldPolicy::Ask,
        },
    );
    ui.label(theme::faint(folder.display().to_string()));
    ui.add_space(12.0);

    let arrow = if draft.more { "▾" } else { "▸" };
    if ui
        .add(
            egui::Label::new(
                RichText::new(format!("{arrow} {}", t.more_options))
                    .font(theme::medium_font(13.0))
                    .color(c::LINK),
            )
            .sense(Sense::click()),
        )
        .clicked()
    {
        draft.more = !draft.more;
    }
    if draft.more {
        ui.add_space(4.0);
        widgets::label(ui, t.game_arguments);
        widgets::field(ui, &mut draft.args, "--touch", width);
        ui.add_space(8.0);
        widgets::label(ui, t.before_older_worlds);
        for (policy, label) in [
            (WorldPolicy::Ask, t.policy_ask),
            (WorldPolicy::Backup, t.policy_backup),
            (WorldPolicy::Play, t.policy_play),
        ] {
            if widgets::radio(ui, draft.policy == policy, label).clicked() {
                draft.policy = policy;
            }
        }
    }
}

/// The version of the official server, or why none is known.
fn official_build(app: &App) -> String {
    let t = app.t;
    let hash = app.official_hash();
    match (
        hash,
        hash.and_then(|h| app.index.as_ref().and_then(|i| i.speaking(h))),
    ) {
        (Some(_), Some(build)) => build.version.clone(),
        (Some(_), None) => t.official_no_build.into(),
        (None, _) if app.official_error => t.hub_unreachable.into(),
        (None, _) => app
            .index
            .as_ref()
            .and_then(|i| i.latest(Channel::Nightly))
            .map(|b| b.version.clone())
            .unwrap_or_else(|| "…".into()),
    }
}

/// The versions a fixed installation may run, in a dropdown.
fn fixed_picker(app: &App, ui: &mut Ui, draft: &mut Draft) {
    let t = app.t;
    let builds: Vec<_> = app
        .builds()
        .into_iter()
        .filter(|b| b.file().is_some() || app.installed.contains(&b.version))
        .collect();
    let label = |version: &str, channel: Channel, day: &str| {
        let channel = match channel {
            Channel::Stable => t.channel_stable,
            Channel::Nightly => t.channel_nightly,
        };
        format!("{version} · {channel} · {day}")
    };
    let current = builds
        .iter()
        .find(|b| b.version == draft.fixed)
        .map(|b| label(&b.version, b.channel, &b.day()))
        .unwrap_or_else(|| {
            if draft.fixed.is_empty() {
                t.choose_version.to_string()
            } else {
                draft.fixed.clone()
            }
        });
    let button = ui.add(Button::new(format!("{current}  ▾")).small());
    egui::Popup::menu(&button)
        .frame(widgets::menu_frame())
        .show(|ui| {
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    ui.set_min_width(340.0);
                    for build in &builds {
                        let mut text = label(&build.version, build.channel, &build.day());
                        if app.installed.contains(&build.version) {
                            text.push_str(&format!(" · {}", t.installed));
                        }
                        if widgets::menu_item(ui, &text, false).clicked() {
                            draft.fixed = build.version.clone();
                        }
                    }
                });
        });
}

fn foot(app: &App, ui: &mut Ui, draft: &Draft) -> Outcome {
    let t = app.t;
    let mut outcome = Outcome::Keep;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if draft.editing.is_some()
            && app.config.installations.len() > 1
            && ui.add(Button::danger(t.delete)).clicked()
        {
            outcome = Outcome::Delete;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let save = if draft.editing.is_some() {
                t.save
            } else {
                t.create
            };
            if ui
                .add_enabled(
                    draft.valid(),
                    Button::primary(save).min_size(vec2(110.0, 36.0)),
                )
                .clicked()
            {
                outcome = Outcome::Save;
            }
            if ui.add(Button::new(t.cancel)).clicked() {
                outcome = Outcome::Cancel;
            }
        });
    });
    outcome
}

fn worlds_of(draft: &Draft) -> Worlds {
    match draft.worlds {
        WorldsKind::Own | WorldsKind::CopyFromGame => Worlds::Own,
        WorldsKind::Share => Worlds::SharedWith(draft.share_with.clone()),
        WorldsKind::Default => Worlds::Default,
    }
}

/// Saves the draft: changes its installation, or adds a new one (and downloads its version).
fn apply(app: &mut App, ctx: &egui::Context, draft: &Draft) {
    let track = draft.track();
    let worlds = worlds_of(draft);
    let name = draft.name.trim().to_string();
    let id = match &draft.editing {
        Some(id) => {
            if let Some(installation) = app.config.get_mut(id) {
                installation.name = name;
                installation.icon = Some(draft.icon);
                installation.track = track;
                installation.worlds = worlds;
                installation.args = draft.args.clone();
                installation.world_policy = draft.policy;
            }
            id.clone()
        }
        None => {
            let id = app.config.new_id(&name);
            app.config.installations.push(Installation {
                id: id.clone(),
                name,
                icon: Some(draft.icon),
                track,
                worlds,
                last_played: None,
                last_version: None,
                args: draft.args.clone(),
                world_policy: draft.policy,
            });
            id
        }
    };
    if draft.worlds == WorldsKind::CopyFromGame {
        if let Some(installation) = app.config.get(&id).cloned() {
            let to = app.config.game_folder(&app.layout, &installation);
            match crate::worlds::import(&crate::paths::default_game_folder(), &to) {
                Ok(n) => app.info(fill(app.t.worlds_copied, &[&n.to_string()])),
                Err(e) => app.error(format!("{}: {e}", app.t.copy_failed)),
            }
        }
    }
    app.save();
    if draft.editing.is_none() {
        app.config.selected = Some(id.clone());
        app.save();
        if let Some(version) = app.version_of(&id) {
            if !app.installed.contains(&version) {
                app.download(ctx, &version, Some(id), false);
            }
        }
        app.tab = Tab::Play;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn named(
        config: &Config,
        id: &str,
        name: &str,
        track: Track,
        played: Option<u64>,
    ) -> Installation {
        let mut installation = config.installations[0].clone();
        installation.id = id.into();
        installation.name = name.into();
        installation.track = track;
        installation.last_played = played;
        installation
    }

    #[test]
    fn the_list_searches_filters_by_channel_and_sorts() {
        let config = Config::default();
        let list = vec![
            named(&config, "a", "Zeta stable", Track::Stable, Some(10)),
            named(&config, "b", "alpha nightly", Track::Nightly, Some(30)),
            named(
                &config,
                "c",
                "Old build",
                Track::Fixed("0.26.0".into()),
                None,
            ),
            named(
                &config,
                "d",
                "Pinned nightly",
                Track::Fixed("0.27.0-nightly.20261201".into()),
                Some(20),
            ),
        ];
        let ids = |v: Vec<&Installation>| v.into_iter().map(|i| i.id.clone()).collect::<Vec<_>>();

        // The most recently played first, those never played last
        let by_play = ids(visible(&list, "", Sort::LastPlayed, true, true));
        assert_eq!(by_play.first().map(String::as_str), Some("b"));
        assert_eq!(by_play.last().map(String::as_str), Some("c"));
        // By name, whatever the case
        let by_name = ids(visible(&list, "", Sort::Name, true, true));
        assert_eq!(by_name.first().map(String::as_str), Some("b"));
        // A fixed nightly counts as a nightly, a fixed release as a stable
        for id in ids(visible(&list, "", Sort::Name, false, true)) {
            assert!(list.iter().find(|i| i.id == id).unwrap().is_nightly());
        }
        for id in ids(visible(&list, "", Sort::Name, true, false)) {
            assert!(!list.iter().find(|i| i.id == id).unwrap().is_nightly());
        }
        // The search ignores the case and keeps the order
        assert_eq!(
            ids(visible(&list, "NIGHT", Sort::LastPlayed, true, true)),
            ["b", "d"]
        );
        assert!(visible(&list, "nothing like it", Sort::Name, true, true).is_empty());
    }
}
