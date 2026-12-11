//! The windows over the screens: an installation made or changed, the worlds to save before a
//! newer build opens them, a game that crashed, an installation deleted.

use egui::{Align, Layout, RichText, Sense, Stroke, Vec2};

use super::{screens::cover, theme, App, Dialog};
use crate::{
    config::{Image, Installation, Track, WorldPolicy, Worlds},
    i18n::fill,
    index::Channel,
    launch::Exit,
    worlds::World,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Stable,
    Nightly,
    Fixed,
    Official,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WorldsKind {
    Own,
    CopyFromStable,
    Share,
    Default,
}

/// An installation being made or changed.
pub struct Draft {
    /// The id of the installation changed, `None` for a new one.
    pub editing: Option<String>,
    pub name: String,
    pub image: Image,
    pub track: TrackKind,
    pub fixed: String,
    pub worlds: WorldsKind,
    pub share_with: String,
    pub args: String,
    pub policy: WorldPolicy,
}

impl Draft {
    pub fn new(app: &App) -> Self {
        Self {
            editing: None,
            name: app.t.new_installation_name.into(),
            image: Image::Village,
            track: TrackKind::Nightly,
            fixed: app
                .index
                .as_ref()
                .and_then(|i| i.versions.first())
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
        }
    }

    pub fn edit(app: &App, installation: &Installation) -> Self {
        let mut draft = Self::new(app);
        draft.editing = Some(installation.id.clone());
        draft.name = installation.name.clone();
        draft.image = installation.image;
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
        draft
    }
}

pub struct WorldsCheck {
    pub installation: String,
    pub version: String,
    pub worlds: Vec<World>,
    pub backup: bool,
    pub remember: bool,
}

impl WorldsCheck {
    pub fn new(installation: &str, version: &str, worlds: Vec<World>) -> Self {
        Self {
            installation: installation.into(),
            version: version.into(),
            worlds,
            backup: true,
            remember: false,
        }
    }
}

pub struct Crash {
    pub installation: String,
    pub version: String,
    pub exit: Exit,
    pub tail: Vec<String>,
    /// An installed version older than the one that crashed.
    pub previous: Option<String>,
}

pub struct Delete {
    pub id: String,
    pub worlds_too: bool,
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut dialog) = app.dialog.take() else {
        return;
    };
    let keep = match &mut dialog {
        Dialog::Edit(draft) => edit(app, ctx, draft),
        Dialog::Worlds(check) => worlds(app, ctx, check),
        Dialog::Crash(crash) => crashed(app, ctx, crash),
        Dialog::Delete(delete) => remove(app, ctx, delete),
    };
    // A button may have opened another window: it wins
    if keep && app.dialog.is_none() {
        app.dialog = Some(dialog);
    }
}

fn modal(
    ctx: &egui::Context,
    id: &str,
    width: f32,
    content: impl FnOnce(&mut egui::Ui) -> bool,
) -> bool {
    let response = egui::Modal::new(egui::Id::unique(id))
        .frame(
            egui::Frame::new()
                .fill(theme::PANEL)
                .stroke(Stroke::new(1.0, theme::LINE_HI))
                .corner_radius(12)
                .inner_margin(24),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            content(ui)
        });
    response.inner && !response.should_close()
}

fn edit(app: &mut App, ctx: &egui::Context, draft: &mut Draft) -> bool {
    let t = app.t;
    modal(ctx, "edit", 560.0, |ui| {
        ui.label(theme::heading(if draft.editing.is_some() {
            t.modify_installation
        } else {
            t.new_installation
        }));
        ui.add_space(8.0);
        ui.label(theme::faint(t.name));
        ui.add(egui::TextEdit::singleline(&mut draft.name).desired_width(f32::INFINITY));
        ui.add_space(4.0);
        ui.label(theme::faint(t.image));
        ui.horizontal(|ui| {
            for image in Image::ALL {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(96.0, 54.0), Sense::click());
                cover(ui, image, rect, 6);
                if draft.image == image {
                    ui.painter().rect_stroke(
                        rect,
                        6.0,
                        Stroke::new(2.0, theme::ACCENT),
                        egui::StrokeKind::Outside,
                    );
                }
                if response.clicked() {
                    draft.image = image;
                }
            }
        });
        ui.add_space(4.0);
        ui.label(theme::faint(t.version));
        ui.radio_value(&mut draft.track, TrackKind::Nightly, t.track_nightly_hint);
        ui.radio_value(&mut draft.track, TrackKind::Stable, t.track_stable_hint);
        ui.horizontal(|ui| {
            ui.radio_value(&mut draft.track, TrackKind::Fixed, t.track_fixed_hint);
            if draft.track == TrackKind::Fixed {
                egui::ComboBox::from_id_salt("fixed")
                    .selected_text(&draft.fixed)
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        let versions: Vec<(String, Channel, String)> = app
                            .index
                            .as_ref()
                            .map(|i| {
                                i.versions
                                    .iter()
                                    .filter(|b| b.file().is_some())
                                    .map(|b| (b.version.clone(), b.channel, b.day()))
                                    .collect()
                            })
                            .unwrap_or_default();
                        for (version, _, day) in versions {
                            let installed = if app.installed.contains(&version) {
                                format!(" · {}", t.installed)
                            } else {
                                String::new()
                            };
                            ui.selectable_value(
                                &mut draft.fixed,
                                version.clone(),
                                format!("{version} · {day}{installed}"),
                            );
                        }
                    });
            }
        });
        ui.radio_value(&mut draft.track, TrackKind::Official, t.track_official_hint);
        ui.add_space(4.0);
        ui.label(theme::faint(t.worlds));
        ui.radio_value(&mut draft.worlds, WorldsKind::Own, t.worlds_own_hint);
        if draft.editing.is_none() {
            ui.radio_value(
                &mut draft.worlds,
                WorldsKind::CopyFromStable,
                t.worlds_copy_hint,
            );
        }
        ui.horizontal(|ui| {
            ui.radio_value(&mut draft.worlds, WorldsKind::Share, t.worlds_share_hint);
            if draft.worlds == WorldsKind::Share {
                let others: Vec<(String, String)> = app
                    .config
                    .installations
                    .iter()
                    .filter(|i| Some(&i.id) != draft.editing.as_ref())
                    .map(|i| (i.id.clone(), i.name.clone()))
                    .collect();
                let current = others
                    .iter()
                    .find(|(id, _)| *id == draft.share_with)
                    .map(|(_, n)| n.clone())
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt("share")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (id, name) in others {
                            ui.selectable_value(&mut draft.share_with, id, name);
                        }
                    });
            }
        });
        ui.radio_value(
            &mut draft.worlds,
            WorldsKind::Default,
            t.worlds_default_hint,
        );
        ui.collapsing(t.advanced, |ui| {
            ui.label(theme::faint(t.game_arguments));
            ui.add(
                egui::TextEdit::singleline(&mut draft.args)
                    .hint_text("--touch")
                    .desired_width(f32::INFINITY),
            );
            ui.label(theme::faint(t.before_older_worlds));
            ui.horizontal(|ui| {
                ui.radio_value(&mut draft.policy, WorldPolicy::Ask, t.policy_ask);
                ui.radio_value(&mut draft.policy, WorldPolicy::Backup, t.policy_backup);
                ui.radio_value(&mut draft.policy, WorldPolicy::Play, t.policy_play);
            });
        });
        ui.add_space(12.0);
        let mut keep = true;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let confirm = if draft.editing.is_some() {
                t.save
            } else {
                t.create_and_install
            };
            let valid = !draft.name.trim().is_empty()
                && (draft.track != TrackKind::Fixed || !draft.fixed.is_empty());
            if ui.add_enabled(valid, theme::primary(confirm)).clicked() {
                apply(app, ui.ctx(), draft);
                keep = false;
            }
            if ui.button(t.cancel).clicked() {
                keep = false;
            }
        });
        keep
    })
}

fn apply(app: &mut App, ctx: &egui::Context, draft: &Draft) {
    let track = match draft.track {
        TrackKind::Stable => Track::Stable,
        TrackKind::Nightly => Track::Nightly,
        TrackKind::Fixed => Track::Fixed(draft.fixed.clone()),
        TrackKind::Official => Track::Official,
    };
    let worlds = match draft.worlds {
        WorldsKind::Own | WorldsKind::CopyFromStable => Worlds::Own,
        WorldsKind::Share => Worlds::SharedWith(draft.share_with.clone()),
        WorldsKind::Default => Worlds::Default,
    };
    let name = draft.name.trim().to_string();
    let id = match &draft.editing {
        Some(id) => {
            if let Some(installation) = app.config.get_mut(id) {
                installation.name = name;
                installation.image = draft.image;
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
                image: draft.image,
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
    if draft.worlds == WorldsKind::CopyFromStable {
        let installation = app.config.get(&id).cloned().unwrap();
        let to = app.config.game_folder(&app.layout, &installation);
        match crate::worlds::import(&crate::paths::default_game_folder(), &to) {
            Ok(n) => app.info(fill(app.t.worlds_copied, &[&n.to_string()])),
            Err(e) => app.error(format!("{}: {e}", app.t.copy_failed)),
        }
    }
    app.config.selected = Some(id.clone());
    app.save();
    if draft.editing.is_none() {
        if let Some(version) = app.version_of(&id) {
            if !app.installed.contains(&version) {
                app.download(ctx, &version, Some(id), false);
            }
        }
        app.screen = super::Screen::Play;
    }
}

fn worlds(app: &mut App, ctx: &egui::Context, check: &mut WorldsCheck) -> bool {
    let t = app.t;
    let french = app.french();
    modal(ctx, "worlds", 520.0, |ui| {
        ui.label(theme::heading(&fill(
            t.older_worlds_title,
            &[&check.worlds.len().to_string()],
        )));
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .show(ui, |ui| {
                for world in &check.worlds {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&world.name).strong());
                        ui.label(theme::faint(format!(
                            "{} · {}",
                            world
                                .format
                                .map(|f| fill(t.format_n, &[&f.to_string()]))
                                .unwrap_or_else(|| t.format_unknown.into()),
                            theme::size(world.size, french)
                        )));
                    });
                }
            });
        ui.add_space(6.0);
        ui.label(theme::dim(fill(t.older_worlds_explain, &[&check.version])));
        ui.add_space(6.0);
        ui.radio_value(&mut check.backup, true, t.backup_then_play);
        ui.radio_value(&mut check.backup, false, t.play_without_backup);
        ui.checkbox(&mut check.remember, t.always_for_installation);
        ui.label(theme::faint(t.backups_kept));
        ui.add_space(10.0);
        let mut keep = true;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(theme::primary(if check.backup {
                    t.backup_and_play
                } else {
                    t.play_short
                }))
                .clicked()
            {
                if check.remember {
                    if let Some(i) = app.config.get_mut(&check.installation) {
                        i.world_policy = if check.backup {
                            WorldPolicy::Backup
                        } else {
                            WorldPolicy::Play
                        };
                    }
                    app.save();
                }
                if check.backup {
                    let worlds = std::mem::take(&mut check.worlds);
                    app.backup(&check.installation, &worlds);
                }
                let (id, version) = (check.installation.clone(), check.version.clone());
                app.launch_now(ui.ctx(), &id, &version);
                keep = false;
            }
            if ui.button(t.cancel).clicked() {
                keep = false;
            }
        });
        keep
    })
}

fn crashed(app: &mut App, ctx: &egui::Context, crash: &mut Crash) -> bool {
    let t = app.t;
    let name = app
        .config
        .get(&crash.installation)
        .map(|i| i.name.clone())
        .unwrap_or_default();
    modal(ctx, "crash", 680.0, |ui| {
        ui.label(
            RichText::new(t.game_stopped)
                .size(24.0)
                .strong()
                .color(theme::ERR),
        );
        let code = crash
            .exit
            .code
            .map(|c| fill(t.exit_code, &[&c.to_string()]))
            .unwrap_or_else(|| t.killed.into());
        ui.label(theme::dim(format!(
            "{name} · {} · {} · {code}",
            crash.version,
            fill(t.after_minutes, &[&(crash.exit.seconds / 60).to_string()])
        )));
        ui.add_space(8.0);
        ui.label(theme::faint(fill(
            t.end_of_log,
            &[&crash.exit.log.display().to_string()],
        )));
        egui::Frame::new()
            .fill(theme::SIDEBAR)
            .corner_radius(8)
            .inner_margin(10)
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .max_height(220.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &crash.tail {
                            let color = if line.contains("panicked") || line.contains("ERROR") {
                                theme::ERR
                            } else if line.contains("WARN") {
                                theme::ACCENT_HI
                            } else {
                                theme::DIM
                            };
                            ui.label(RichText::new(line).monospace().color(color));
                        }
                    });
            });
        ui.add_space(10.0);
        let mut keep = true;
        ui.horizontal(|ui| {
            let relaunch =
                egui::Button::new(theme::pixel_text(t.relaunch, 22.0).color(theme::ON_ACCENT))
                    .fill(theme::ACCENT)
                    .min_size(Vec2::new(170.0, 44.0));
            if ui.add(relaunch).clicked() {
                let (id, version) = (crash.installation.clone(), crash.version.clone());
                app.launch_now(ui.ctx(), &id, &version);
                keep = false;
            }
            if let Some(previous) = crash.previous.clone() {
                if ui
                    .button(fill(t.play_previous, &[&previous]))
                    .on_hover_text(t.same_worlds)
                    .clicked()
                {
                    let id = crash.installation.clone();
                    app.check_worlds(ui.ctx(), &id, &previous);
                    keep = false;
                }
            }
        });
        ui.horizontal(|ui| {
            let copied = app.copied.is_some_and(|at| at.elapsed().as_secs() < 3);
            if ui
                .button(if copied { t.copied } else { t.copy_report })
                .on_hover_text(t.copy_report_hint)
                .clicked()
            {
                ui.ctx().copy_text(app.crash_report(crash));
                app.copied = Some(std::time::Instant::now());
            }
            if ui.button(t.open_log).clicked() {
                let _ = open::that(&crash.exit.log);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t.close).clicked() {
                    keep = false;
                }
            });
        });
        keep
    })
}

fn remove(app: &mut App, ctx: &egui::Context, delete: &mut Delete) -> bool {
    let t = app.t;
    let Some(installation) = app.config.get(&delete.id).cloned() else {
        return false;
    };
    let sharers = app
        .config
        .installations
        .iter()
        .filter(|i| i.worlds == Worlds::SharedWith(installation.id.clone()))
        .count();
    // Its own folder, used by others: it cannot go before them
    let blocked = installation.worlds == Worlds::Own && sharers > 0;
    modal(ctx, "delete", 460.0, |ui| {
        ui.label(theme::heading(&fill(t.delete_title, &[&installation.name])));
        if blocked {
            ui.label(
                RichText::new(fill(t.delete_blocked, &[&sharers.to_string()])).color(theme::ERR),
            );
        } else {
            ui.label(theme::dim(t.delete_explain));
        }
        let own = installation.worlds == Worlds::Own && !blocked;
        if own {
            ui.checkbox(
                &mut delete.worlds_too,
                RichText::new(t.delete_worlds_too).color(theme::ERR),
            );
        }
        ui.add_space(10.0);
        let mut keep = true;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button =
                egui::Button::new(RichText::new(t.delete).color(theme::ERR)).fill(theme::ERR_BG);
            if ui.add_enabled(!blocked, button).clicked() {
                if own && delete.worlds_too {
                    let _ = std::fs::remove_dir_all(app.layout.profile(&installation.id));
                }
                // Those that shared its folder, which was another's, keep that folder
                for other in app.config.installations.iter_mut() {
                    if other.worlds == Worlds::SharedWith(installation.id.clone()) {
                        other.worlds = installation.worlds.clone();
                    }
                }
                app.config.installations.retain(|i| i.id != installation.id);
                if app.config.selected.as_deref() == Some(installation.id.as_str()) {
                    app.config.selected = None;
                }
                app.save();
                keep = false;
            }
            if ui.button(t.cancel).clicked() {
                keep = false;
            }
        });
        keep
    })
}
