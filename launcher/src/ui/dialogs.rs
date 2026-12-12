//! The windows over the pages: the worlds to save before a newer build opens them, a game that
//! crashed, an installation deleted.

use egui::{Align, Layout, RichText};

use super::{
    theme::{self, c},
    widgets::{self, Button},
    App, Dialog,
};
use crate::{
    config::{WorldPolicy, Worlds},
    i18n::fill,
    launch::Exit,
    worlds::World,
};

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
        .backdrop_color(egui::Color32::from_black_alpha(153))
        .frame(
            egui::Frame::new()
                .fill(c::SURFACE)
                .stroke(egui::Stroke::new(2.0, c::LINE))
                .inner_margin(22)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 10],
                    blur: 30,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(160),
                }),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            content(ui)
        });
    response.inner && !response.should_close()
}

/// The buttons at the foot of a window, at its right; `add` lays them out right to left.
fn buttons(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(14.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        add(ui);
    });
}

fn worlds(app: &mut App, ctx: &egui::Context, check: &mut WorldsCheck) -> bool {
    let t = app.t;
    let french = app.french();
    modal(ctx, "worlds", 520.0, |ui| {
        ui.label(theme::heading(&fill(
            t.older_worlds_title,
            &[&check.worlds.len().to_string()],
        )));
        ui.add_space(8.0);
        ui.label(RichText::new(fill(t.older_worlds_explain, &[&check.version])).color(c::FG_2));
        ui.add_space(10.0);
        egui::Frame::new()
            .fill(c::INSET)
            .stroke(egui::Stroke::new(2.0, c::LINE_SOFT))
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .max_height(160.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        for world in &check.worlds {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&world.name)
                                        .font(theme::medium_font(14.0))
                                        .color(c::FG_STRONG),
                                );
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
            });
        ui.add_space(10.0);
        if widgets::radio(ui, check.backup, t.backup_then_play).clicked() {
            check.backup = true;
        }
        if widgets::radio(ui, !check.backup, t.play_without_backup).clicked() {
            check.backup = false;
        }
        ui.add_space(4.0);
        widgets::check(ui, &mut check.remember, t.always_for_installation);
        ui.label(theme::faint(t.backups_kept));
        let mut keep = true;
        buttons(ui, |ui| {
            let go = Button::primary(if check.backup {
                t.backup_and_play
            } else {
                t.play_short
            });
            if ui.add(go).clicked() {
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
            if ui.add(Button::new(t.cancel)).clicked() {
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
    modal(ctx, "crash", 660.0, |ui| {
        ui.label(theme::heading(t.game_stopped).color(c::DANGER));
        let code = crash
            .exit
            .code
            .map(|c| fill(t.exit_code, &[&c.to_string()]))
            .unwrap_or_else(|| t.killed.into());
        ui.label(theme::muted(format!(
            "{name} · {} · {} · {code}",
            crash.version,
            fill(t.after_minutes, &[&(crash.exit.seconds / 60).to_string()])
        )));
        ui.add_space(10.0);
        ui.label(theme::faint(fill(
            t.end_of_log,
            &[&crash.exit.log.display().to_string()],
        )));
        egui::Frame::new()
            .fill(c::INSET)
            .stroke(egui::Stroke::new(2.0, c::LINE_SOFT))
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::both()
                    .max_height(220.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &crash.tail {
                            let color = if line.contains("panicked") || line.contains("ERROR") {
                                c::DANGER
                            } else if line.contains("WARN") {
                                c::WARN
                            } else {
                                c::MUTED
                            };
                            ui.label(RichText::new(line).monospace().color(color));
                        }
                    });
            });
        let mut keep = true;
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if ui.add(Button::primary(t.relaunch)).clicked() {
                let (id, version) = (crash.installation.clone(), crash.version.clone());
                app.launch_now(ui.ctx(), &id, &version);
                keep = false;
            }
            if let Some(previous) = crash.previous.clone() {
                let older = Button::new(fill(t.play_previous, &[&previous])).hint(t.same_worlds);
                if ui.add(older).clicked() {
                    let id = crash.installation.clone();
                    app.check_worlds(ui.ctx(), &id, &previous);
                    keep = false;
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let copied = app.copied.is_some_and(|at| at.elapsed().as_secs() < 3);
            let copy = Button::new(if copied { t.copied } else { t.copy_report })
                .small()
                .hint(t.copy_report_hint);
            if ui.add(copy).clicked() {
                ui.ctx().copy_text(app.crash_report(crash));
                app.copied = Some(std::time::Instant::now());
            }
            if ui.add(Button::new(t.open_log).small()).clicked() {
                let _ = open::that(&crash.exit.log);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new(t.close).small()).clicked() {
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
        ui.add_space(6.0);
        if blocked {
            ui.label(theme::danger(fill(
                t.delete_blocked,
                &[&sharers.to_string()],
            )));
        } else {
            ui.label(RichText::new(t.delete_explain).color(c::FG_2));
        }
        let own = installation.worlds == Worlds::Own && !blocked;
        if own {
            ui.add_space(8.0);
            widgets::check(ui, &mut delete.worlds_too, t.delete_worlds_too);
        }
        let mut keep = true;
        buttons(ui, |ui| {
            if ui.add_enabled(!blocked, Button::danger(t.delete)).clicked() {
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
                // The form of the installation deleted closes with it
                if app.form.as_ref().and_then(|f| f.editing.as_deref())
                    == Some(installation.id.as_str())
                {
                    app.form = None;
                }
                app.save();
                keep = false;
            }
            if ui.add(Button::new(t.cancel)).clicked() {
                keep = false;
            }
        });
        keep
    })
}
