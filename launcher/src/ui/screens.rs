//! The sidebar and the six screens.

use egui::{
    Align, Align2, Color32, FontId, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, UiBuilder,
    Vec2,
};

use super::{
    assets,
    theme::{self, tokens},
    widgets::{self, Button, TagKind},
    App, Dialog, Screen,
};
use crate::{
    config::{Image, Track, Worlds},
    i18n::{self, fill},
    index::{Build, Channel},
    install::{self, Stage},
    selfupdate,
};

/// Draws `image` over `rect`, cropped to fill it.
pub fn cover(ui: &egui::Ui, image: Image, rect: Rect, radius: u8) {
    let (uri, bytes) = assets::picture(image);
    let aspect = if image == Image::Abyss {
        910.0 / 512.0
    } else {
        16.0 / 9.0
    };
    let wanted = rect.width() / rect.height().max(1.0);
    let uv = if wanted > aspect {
        let h = aspect / wanted;
        Rect::from_min_max(
            Pos2::new(0.0, (1.0 - h) / 2.0),
            Pos2::new(1.0, (1.0 + h) / 2.0),
        )
    } else {
        let w = wanted / aspect;
        Rect::from_min_max(
            Pos2::new((1.0 - w) / 2.0, 0.0),
            Pos2::new((1.0 + w) / 2.0, 1.0),
        )
    };
    egui::Image::from_bytes(uri, bytes)
        .uv(uv)
        .corner_radius(radius)
        .paint_at(ui, rect);
}

/// A dark fade from the bottom of `rect`, so that text reads over a picture.
fn fade(ui: &egui::Ui, rect: Rect, from: f32) {
    let top = rect.top() + rect.height() * from;
    let clear = Color32::from_rgba_unmultiplied(0x11, 0x13, 0x18, 0);
    let dark = Color32::from_rgba_unmultiplied(0x11, 0x13, 0x18, 240);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(Pos2::new(rect.left(), top), clear);
    mesh.colored_vertex(Pos2::new(rect.right(), top), clear);
    mesh.colored_vertex(rect.left_bottom(), dark);
    mesh.colored_vertex(rect.right_bottom(), dark);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

pub fn sidebar(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t;
    egui::Panel::left("navigation")
        .exact_size(212.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(theme::tokens().slot)
                .inner_margin(Margin::symmetric(14, 18)),
        )
        .show(ui, |ui| {
            ui.add(
                egui::Image::from_bytes("bytes://title.png", assets::TITLE)
                    .fit_to_exact_size(Vec2::new(184.0, 30.0))
                    .texture_options(egui::TextureOptions::NEAREST),
            );
            ui.label(theme::faint(t.launcher));
            ui.add_space(18.0);
            for (screen, label) in [
                (Screen::Play, t.nav_play),
                (Screen::Installations, t.nav_installations),
                (Screen::Versions, t.nav_versions),
                (Screen::News, t.nav_news),
                (Screen::Official, t.nav_official),
                (Screen::Settings, t.nav_settings),
            ] {
                let selected = app.screen == screen;
                let button =
                    egui::Button::new(RichText::new(label).size(15.0).color(if selected {
                        theme::tokens().accent_hi
                    } else {
                        theme::tokens().muted
                    }))
                    .fill(if selected {
                        theme::tokens().raise
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::NONE)
                    .min_size(Vec2::new(184.0, 36.0));
                if ui.add(button).clicked() {
                    app.screen = screen;
                    if screen == Screen::Official {
                        app.refresh_official(ui.ctx());
                    }
                }
            }

            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                let ctx = ui.ctx().clone();
                ui.label(theme::faint(format!(
                    "{} {}",
                    t.launcher,
                    selfupdate::VERSION
                )));
                if app.updated {
                    if ui
                        .add(widgets::Button::accent(t.restart_to_update))
                        .clicked()
                    {
                        let _ = selfupdate::restart();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else if let Some((progress, _)) = &app.update {
                    widgets::gauge(ui, progress.fraction(), Vec2::new(184.0, 12.0));
                } else if let Some(entry) = app
                    .index
                    .as_ref()
                    .filter(|_| app.config.settings.check_updates)
                    .and_then(selfupdate::newer)
                {
                    let label = fill(t.launcher_update, &[&entry.version]);
                    if ui.add(widgets::Button::accent(&label)).clicked() {
                        app.start_update(&ctx);
                    }
                }
                if app.index_offline || (app.index.is_none() && app.index_error.is_some()) {
                    ui.label(
                        RichText::new(t.offline)
                            .color(theme::tokens().danger)
                            .size(12.5),
                    );
                }
                for game in &app.games {
                    let name = app
                        .config
                        .get(&game.installation)
                        .map(|i| i.name.clone())
                        .unwrap_or_default();
                    ui.label(
                        RichText::new(fill(t.in_game, &[&name]))
                            .color(theme::tokens().ok)
                            .size(12.5),
                    );
                }
                for download in &app.downloads {
                    widgets::gauge(ui, download.progress.fraction(), Vec2::new(184.0, 12.0));
                    ui.label(theme::faint(&download.version));
                }
            });
        });
}

pub fn main(app: &mut App, ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(theme::tokens().panel))
        .show(ui, |ui| match app.screen {
            Screen::Play => play(app, ui),
            Screen::Installations => padded(ui, |ui| installations(app, ui)),
            Screen::Versions => padded(ui, |ui| versions(app, ui)),
            Screen::News => padded(ui, |ui| news(app, ui)),
            Screen::Official => padded(ui, |ui| official(app, ui)),
            Screen::Settings => padded(ui, |ui| settings(app, ui)),
        });
}

fn padded(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(Margin::symmetric(28, 24))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, content);
        });
}

/// What `version` is to this launcher: installed, downloading, or its size to download.
fn state_of(app: &App, version: &str) -> String {
    let t = app.t;
    if let Some(download) = app.download_of(version) {
        return match download.progress.stage() {
            Stage::Verifying => t.stage_verify.into(),
            Stage::Unpacking => t.stage_unpack.into(),
            _ => format!(
                "{} {:.0} %",
                t.downloading,
                download.progress.fraction() * 100.0
            ),
        };
    }
    if app.installed.iter().any(|v| v == version) {
        return t.installed.into();
    }
    match app.build(version).and_then(|b| b.file().map(|f| f.size)) {
        Some(size) => fill(t.to_download, &[&theme::size(size, app.french())]),
        None => t.not_for_this_system.into(),
    }
}

fn track_label(app: &App, track: &Track) -> String {
    let t = app.t;
    match track {
        Track::Stable => t.track_stable.into(),
        Track::Nightly => t.track_nightly.into(),
        Track::Fixed(v) => fill(t.track_fixed, &[v]),
        Track::Official => t.track_official.into(),
    }
}

fn play(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    let id = app.selected();
    let Some(installation) = app.config.get(&id).cloned() else {
        return;
    };
    let version = app.version_of(&id);
    let build = version.as_deref().and_then(|v| app.build(v));
    let full = ui.max_rect();
    let bar_height = 104.0;
    let hero = Rect::from_min_max(full.min, Pos2::new(full.max.x, full.max.y - bar_height));
    cover(ui, installation.image, hero, 0);
    fade(ui, hero, 0.35);

    // Over the picture, low on it: the download under way, or what this build brings
    let download = version
        .as_deref()
        .and_then(|v| app.download_of(v))
        .map(|d| d.version.clone());
    let lift = if download.is_some() { 300.0 } else { 220.0 };
    let inner = Rect::from_min_max(
        Pos2::new(
            hero.left() + 36.0,
            (hero.bottom() - lift).max(hero.top() + 20.0),
        ),
        Pos2::new(hero.right() - 36.0, hero.bottom() - 20.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        if let Some(download) = download {
            download_card(app, ui, download);
        } else if let Some(build) = &build {
            headlines(app, ui, build);
        } else if app.index_loading() {
            ui.spinner();
        }
    });

    // The bar: the installation, its state, Play
    let bar = Rect::from_min_max(Pos2::new(full.min.x, full.max.y - bar_height), full.max);
    ui.painter().rect_filled(bar, 0.0, theme::tokens().panel);
    ui.painter().hline(
        bar.x_range(),
        bar.top(),
        Stroke::new(1.0, theme::tokens().bevel_lo),
    );
    ui.scope_builder(
        UiBuilder::new().max_rect(bar.shrink2(Vec2::new(28.0, 20.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.vertical(|ui| {
                    ui.label(theme::faint(t.installation));
                    egui::ComboBox::from_id_salt("installation")
                        .width(260.0)
                        .selected_text(RichText::new(&installation.name).strong())
                        .show_ui(ui, |ui| {
                            for other in app.config.installations.clone() {
                                let text = format!(
                                    "{}  ·  {}",
                                    other.name,
                                    track_label(app, &other.track)
                                );
                                if ui.selectable_label(other.id == id, text).clicked() {
                                    app.config.selected = Some(other.id.clone());
                                    app.save();
                                }
                            }
                        });
                });
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    match &version {
                        Some(v) => {
                            ui.label(RichText::new(v).strong());
                            let mut line = state_of(app, v);
                            if let Some(build) = &build {
                                line = format!("{line} · {}", build.day());
                            }
                            ui.label(theme::dim(line));
                        }
                        None => {
                            ui.label(theme::dim(if app.index_loading() {
                                t.reading_index
                            } else {
                                t.no_version_for_installation
                            }));
                        }
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let running = app.game_of(&id).is_some();
                    let downloading = version
                        .as_deref()
                        .is_some_and(|v| app.download_of(v).is_some());
                    let label = if running {
                        t.playing
                    } else if downloading {
                        t.installing
                    } else {
                        t.play
                    };
                    let button =
                        egui::Button::new(theme::pixel_text(label, 30.0).color(theme::on_accent()))
                            .fill(if running || downloading {
                                theme::tokens().accent_lo
                            } else {
                                theme::tokens().accent
                            })
                            .stroke(Stroke::new(2.0, theme::tokens().accent_hi))
                            .corner_radius(6)
                            .min_size(Vec2::new(230.0, 62.0));
                    if ui.add_enabled(!running && !downloading, button).clicked() {
                        app.play(&ctx, &id);
                    }
                });
            });
        },
    );
}

fn headlines(app: &mut App, ui: &mut egui::Ui, build: &Build) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    if build.channel == Channel::Nightly {
        widgets::kind_tag(ui, "NIGHTLY", TagKind::Nightly);
    } else {
        widgets::kind_tag(ui, "STABLE", TagKind::Stable);
    }
    let title = match build.channel {
        Channel::Nightly => fill(t.news_of_nightly, &[&build.day()]),
        Channel::Stable => fill(t.news_of_version, &[&build.version]),
    };
    ui.label(
        RichText::new(title)
            .size(28.0)
            .strong()
            .color(theme::tokens().text),
    );
    if let Some(Ok(notes)) = app.notes_of(&ctx, build) {
        let items: Vec<String> = notes
            .sections
            .iter()
            .flat_map(|s| &s.areas)
            .flat_map(|a| &a.items)
            .take(3)
            .cloned()
            .collect();
        for item in items {
            ui.add(egui::Label::new(RichText::new(format!("•  {item}")).size(15.0)).truncate());
        }
    }
    if ui
        .link(RichText::new(t.all_news).color(theme::tokens().accent_hi))
        .clicked()
    {
        app.news_version = Some(build.version.clone());
        app.screen = Screen::News;
    }
}

fn download_card(app: &mut App, ui: &mut egui::Ui, version: String) {
    let t = app.t;
    let Some(download) = app.download_of(&version) else {
        return;
    };
    let (fraction, done, total, speed, stage) = (
        download.progress.fraction(),
        download
            .progress
            .done
            .load(std::sync::atomic::Ordering::Relaxed),
        download
            .progress
            .total
            .load(std::sync::atomic::Ordering::Relaxed),
        download.speed(),
        download.progress.stage(),
    );
    let french = app.french();
    let mut cancel = false;
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(0x11, 0x13, 0x18, 235))
        .stroke(Stroke::new(1.0, theme::tokens().bevel_hi))
        .corner_radius(12)
        .inner_margin(Margin::same(20))
        .show(ui, |ui| {
            ui.set_width(520.0);
            ui.label(theme::faint(t.installing_now));
            ui.label(RichText::new(&version).size(20.0).strong());
            ui.add_space(6.0);
            widgets::gauge(ui, fraction, Vec2::new(ui.available_width(), 14.0));
            let left = if speed > 1.0 && total > done {
                let seconds = ((total - done) as f64 / speed) as u64;
                fill(
                    t.time_left,
                    &[&format!("{}:{:02}", seconds / 60, seconds % 60)],
                )
            } else {
                String::new()
            };
            ui.label(theme::dim(format!(
                "{} / {} · {}/s {}",
                theme::size(done, french),
                theme::size(total, french),
                theme::size(speed as u64, french),
                left
            )));
            ui.add_space(4.0);
            let order = [Stage::Downloading, Stage::Verifying, Stage::Unpacking];
            let now = order.iter().position(|s| *s == stage);
            for (n, (label, _)) in [
                (t.stage_download, 0),
                (t.stage_verify, 1),
                (t.stage_unpack, 2),
            ]
            .into_iter()
            .enumerate()
            {
                let (mark, color) = match now {
                    Some(at) if n < at => ("✔", theme::tokens().ok),
                    Some(at) if n == at => ("●", theme::tokens().accent_hi),
                    _ => ("○", theme::tokens().muted),
                };
                ui.label(RichText::new(format!("{mark}  {label}")).color(color));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add(widgets::Button::new(t.cancel)).clicked() {
                    cancel = true;
                }
                ui.label(theme::faint(t.resumes_later));
            });
        });
    if cancel {
        app.cancel_download(&version);
    }
}

fn installations(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.label(theme::heading(t.nav_installations));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(widgets::Button::accent(t.new_installation))
                .clicked()
            {
                app.dialog = Some(Dialog::Edit(super::dialogs::Draft::new(app)));
            }
        });
    });
    ui.label(theme::dim(t.installations_intro));
    ui.add_space(12.0);

    for installation in app.config.installations.clone() {
        let version = app.version_of(&installation.id);
        let folder = app.config.game_folder(&app.layout, &installation);
        let worlds = crate::worlds::scan(&folder).len();
        widgets::surface(ui, widgets::Surface::Card, 14.0, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(128.0, 72.0), Sense::hover());
                cover(ui, installation.image, rect, 6);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&installation.name).size(17.0).strong());
                        let nightly = matches!(installation.track, Track::Nightly)
                            || version.as_deref().is_some_and(|v| v.contains("nightly"));
                        widgets::kind_tag(
                            ui,
                            track_label(app, &installation.track),
                            if nightly {
                                TagKind::Nightly
                            } else {
                                TagKind::Stable
                            },
                        );
                    });
                    let state = version
                        .as_deref()
                        .map(|v| format!("{v} · {}", state_of(app, v)))
                        .unwrap_or_else(|| t.no_version_for_installation.into());
                    ui.label(theme::dim(state));
                    let where_ = match &installation.worlds {
                        Worlds::Default => t.worlds_default.to_string(),
                        Worlds::Own => t.worlds_own.to_string(),
                        Worlds::SharedWith(other) => fill(
                            t.worlds_shared_with,
                            &[&app
                                .config
                                .get(other)
                                .map(|i| i.name.clone())
                                .unwrap_or_default()],
                        ),
                    };
                    let last = installation
                        .last_played
                        .map(|at| fill(t.last_played, &[&i18n::ago(app.t, at)]))
                        .unwrap_or_else(|| t.never_played.into());
                    ui.label(theme::faint(format!(
                        "{} · {} · {last}",
                        fill(t.worlds_in, &[&where_]),
                        fill(t.worlds_count, &[&worlds.to_string()]),
                    )));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.menu_button(RichText::new("⋯").size(18.0), |ui| {
                        if ui.add(widgets::Button::new(t.modify)).clicked() {
                            app.dialog = Some(Dialog::Edit(super::dialogs::Draft::edit(
                                app,
                                &installation,
                            )));
                        }
                        if ui.add(widgets::Button::new(t.open_folder)).clicked() {
                            let _ = std::fs::create_dir_all(&folder);
                            let _ = open::that(&folder);
                        }
                        if ui.add(widgets::Button::new(t.duplicate)).clicked() {
                            let mut copy = installation.clone();
                            copy.name = fill(t.copy_of, &[&installation.name]);
                            copy.id = app.config.new_id(&copy.name);
                            copy.last_played = None;
                            if copy.worlds == Worlds::Own {
                                copy.worlds = Worlds::SharedWith(installation.id.clone());
                            }
                            app.config.installations.push(copy);
                            app.save();
                        }
                        if let Some(v) = &version {
                            if app.installed.contains(v)
                                && ui.add(widgets::Button::new(t.repair)).clicked()
                            {
                                if app.games.iter().any(|g| &g.version == v) {
                                    app.error(t.close_game_first);
                                } else {
                                    let _ = install::remove(&app.layout, v);
                                    app.installed = install::installed(&app.layout);
                                    app.download(&ctx, v, Some(installation.id.clone()), false);
                                }
                            }
                        }
                        if app.config.installations.len() > 1
                            && ui
                                .button(
                                    RichText::new(t.delete_ellipsis).color(theme::tokens().danger),
                                )
                                .clicked()
                        {
                            app.dialog = Some(Dialog::Delete(super::dialogs::Delete {
                                id: installation.id.clone(),
                                worlds_too: false,
                            }));
                        }
                    });
                    let running = app.game_of(&installation.id).is_some();
                    if ui
                        .add_enabled(
                            !running,
                            widgets::Button::accent(if running {
                                t.playing_short
                            } else {
                                t.play_short
                            }),
                        )
                        .clicked()
                    {
                        app.play(&ctx, &installation.id);
                    }
                });
            });
        });
        ui.add_space(6.0);
    }

    ui.add_space(8.0);
    let disk: u64 = app
        .installed
        .iter()
        .map(|v| install::size_of(&app.layout.version(v)))
        .sum();
    ui.horizontal(|ui| {
        ui.label(theme::faint(fill(
            t.versions_on_disk,
            &[
                &app.installed.len().to_string(),
                &theme::size(disk, app.french()),
            ],
        )));
        let unused = app.unused_versions();
        if !unused.is_empty()
            && ui
                .button(fill(t.remove_unused, &[&unused.len().to_string()]))
                .clicked()
        {
            let removed = app.prune();
            app.info(fill(t.removed_versions, &[&removed.to_string()]));
        }
    });
}

fn versions(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.label(theme::heading(t.nav_versions));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if app.index_loading() {
                ui.spinner();
            } else if ui.add(widgets::Button::new(t.refresh)).clicked() {
                app.refresh_index(&ctx);
            }
        });
    });
    ui.label(theme::dim(t.versions_intro));
    if let Some(error) = &app.index_error {
        ui.label(
            RichText::new(format!("{}: {error}", t.index_unreachable))
                .color(theme::tokens().danger),
        );
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.versions_tab, Channel::Nightly, t.tab_nightly);
        ui.selectable_value(&mut app.versions_tab, Channel::Stable, t.tab_stable);
        widgets::check(ui, &mut app.versions_installed_only, t.installed_only);
    });
    ui.add_space(8.0);

    let builds: Vec<Build> = app
        .index
        .as_ref()
        .map(|i| i.versions.clone())
        .unwrap_or_default()
        .into_iter()
        .chain(
            app.installed
                .iter()
                .filter(|v| app.index.as_ref().is_none_or(|i| i.find(v).is_none()))
                .filter_map(|v| install::build_of(&app.layout, v)),
        )
        .filter(|b| b.channel == app.versions_tab)
        .filter(|b| !app.versions_installed_only || app.installed.contains(&b.version))
        .collect();
    let selected = app
        .versions_selected
        .clone()
        .filter(|v| builds.iter().any(|b| &b.version == v))
        .or_else(|| builds.first().map(|b| b.version.clone()));

    ui.columns(2, |columns| {
        for build in &builds {
            let chosen = selected.as_deref() == Some(build.version.as_str());
            let frame = egui::Frame::new()
                .fill(if chosen {
                    theme::tokens().raise
                } else {
                    theme::tokens().slot
                })
                .stroke(Stroke::new(
                    1.0,
                    if chosen {
                        theme::tokens().accent_lo
                    } else {
                        theme::tokens().bevel_lo
                    },
                ))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(12, 8));
            let response = frame
                .show(&mut columns[0], |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&build.version).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(theme::faint(state_of(app, &build.version)));
                        });
                    });
                    ui.label(theme::faint(format!(
                        "{} · main@{}",
                        build.day(),
                        build.short_commit()
                    )));
                })
                .response
                .interact(Sense::click());
            if response.clicked() {
                app.versions_selected = Some(build.version.clone());
            }
            columns[0].add_space(2.0);
        }
        if builds.is_empty() {
            columns[0].label(theme::dim(t.no_versions));
        }

        let Some(build) = selected.and_then(|v| builds.iter().find(|b| b.version == v)) else {
            return;
        };
        let ui = &mut columns[1];
        widgets::surface(ui, widgets::Surface::Card, 14.0, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&build.version).size(20.0).strong());
            egui::Grid::new("details")
                .num_columns(2)
                .spacing([16.0, 6.0])
                .show(ui, |ui| {
                    ui.label(theme::faint(t.built));
                    ui.label(
                        build
                            .built_at
                            .replace('T', " ")
                            .trim_end_matches('Z')
                            .to_string(),
                    );
                    ui.end_row();
                    ui.label(theme::faint(t.commit));
                    ui.label(RichText::new(build.short_commit()).monospace());
                    ui.end_row();
                    if let Some(file) = build.file() {
                        ui.label(theme::faint(t.archive));
                        ui.label(format!(
                            "{} · SHA-256 {}…",
                            theme::size(file.size, app.french()),
                            &file.sha256[..file.sha256.len().min(12)]
                        ));
                        ui.end_row();
                    }
                    if let Some(protocol) = &build.protocol {
                        ui.label(theme::faint(t.protocol));
                        ui.label(protocol.id.to_string());
                        ui.end_row();
                    }
                    ui.label(theme::faint(t.nav_official));
                    let speaks = match (
                        app.official_hash(),
                        build.protocol.as_ref().and_then(|p| p.hash_value()),
                    ) {
                        (Some(server), Some(own)) if server == own => {
                            RichText::new(t.joins_official).color(theme::tokens().ok)
                        }
                        (Some(_), _) => RichText::new(t.not_official).color(theme::tokens().muted),
                        _ => RichText::new(t.official_unknown).color(theme::tokens().muted),
                    };
                    ui.label(speaks);
                    ui.end_row();
                });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let installed = app.installed.contains(&build.version);
                if app.download_of(&build.version).is_some() {
                    if ui.add(widgets::Button::new(t.cancel)).clicked() {
                        app.cancel_download(&build.version);
                    }
                } else if installed {
                    let used = app.games.iter().any(|g| g.version == build.version);
                    if ui.add_enabled(!used, egui::Button::new(t.delete)).clicked() {
                        let _ = install::remove(&app.layout, &build.version);
                        app.installed = install::installed(&app.layout);
                    }
                } else if build.file().is_some()
                    && ui.add(widgets::Button::accent(t.install)).clicked()
                {
                    app.download(&ctx, &build.version, None, false);
                }
                if ui.add(widgets::Button::new(t.pin)).clicked() {
                    let name = build.version.clone();
                    let id = app.config.new_id(&name);
                    app.config.installations.push(crate::config::Installation {
                        id: id.clone(),
                        name,
                        image: Image::Caves,
                        track: Track::Fixed(build.version.clone()),
                        worlds: Worlds::Own,
                        last_played: None,
                        last_version: None,
                        args: String::new(),
                        world_policy: Default::default(),
                    });
                    app.config.selected = Some(id);
                    app.save();
                    app.info(t.pinned);
                }
                if build.notes_url.is_some()
                    && ui.add(widgets::Button::new(t.notes_of_version)).clicked()
                {
                    app.news_version = Some(build.version.clone());
                    app.screen = Screen::News;
                }
                if let Some(page) = &build.page_url {
                    if ui.add(widgets::Button::new(t.github_page)).clicked() {
                        let _ = open::that(page);
                    }
                }
            });
        });
    });
}

fn news(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    let builds: Vec<Build> = app
        .index
        .as_ref()
        .map(|i| {
            i.versions
                .iter()
                .filter(|b| b.notes_url.is_some())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let current = app
        .news_version
        .clone()
        .filter(|v| builds.iter().any(|b| &b.version == v))
        .or_else(|| {
            app.version_of(&app.selected())
                .filter(|v| builds.iter().any(|b| &b.version == v))
        })
        .or_else(|| builds.first().map(|b| b.version.clone()));
    let Some(build) = current.and_then(|v| builds.into_iter().find(|b| b.version == v)) else {
        ui.label(theme::heading(t.nav_news));
        ui.label(theme::dim(if app.index_loading() {
            t.reading_index
        } else {
            t.no_notes
        }));
        return;
    };
    let title = match build.channel {
        Channel::Nightly => fill(t.news_of_nightly, &[&build.day()]),
        Channel::Stable => fill(t.news_of_version, &[&build.version]),
    };
    ui.horizontal(|ui| {
        ui.label(theme::heading(&title));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let all: Vec<String> = app
                .index
                .as_ref()
                .map(|i| {
                    i.versions
                        .iter()
                        .filter(|b| b.notes_url.is_some())
                        .map(|b| b.version.clone())
                        .collect()
                })
                .unwrap_or_default();
            egui::ComboBox::from_id_salt("news-version")
                .selected_text(&build.version)
                .show_ui(ui, |ui| {
                    for version in all {
                        if ui
                            .selectable_label(version == build.version, &version)
                            .clicked()
                        {
                            app.news_version = Some(version);
                            app.news_kind = None;
                        }
                    }
                });
        });
    });
    ui.label(theme::dim(t.news_intro));

    // A build of another protocol than the one before it joins other servers
    let previous = app.index.as_ref().and_then(|i| {
        i.versions
            .iter()
            .filter(|b| b.channel == build.channel)
            .find(|b| crate::index::compare_versions(&b.version, &build.version).is_lt())
            .cloned()
    });
    if let (Some(previous), Some(protocol)) = (&previous, &build.protocol) {
        if previous
            .protocol
            .as_ref()
            .is_some_and(|p| p.hash != protocol.hash)
        {
            egui::Frame::new()
                .fill(theme::danger_surface())
                .corner_radius(8)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(t.protocol_changed).color(theme::tokens().danger));
                });
        }
    }
    ui.add_space(8.0);

    match app.notes_of(&ctx, &build).cloned() {
        None => {
            ui.spinner();
        }
        Some(Err(e)) => {
            ui.label(
                RichText::new(format!("{}: {e}", t.notes_unreachable))
                    .color(theme::tokens().danger),
            );
        }
        Some(Ok(notes)) => {
            if !notes.introduction.is_empty() {
                ui.label(theme::dim(&notes.introduction));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(
                        app.news_kind.is_none(),
                        fill(t.all_count, &[&notes.items().to_string()]),
                    )
                    .clicked()
                {
                    app.news_kind = None;
                }
                for section in &notes.sections {
                    let count: usize = section.areas.iter().map(|a| a.items.len()).sum();
                    let chosen = app.news_kind.as_deref() == Some(section.kind.as_str());
                    if ui
                        .selectable_label(chosen, format!("{} ({count})", section.kind))
                        .clicked()
                    {
                        app.news_kind = Some(section.kind.clone());
                    }
                }
            });
            ui.add_space(8.0);
            for section in &notes.sections {
                if app.news_kind.as_ref().is_some_and(|k| k != &section.kind) {
                    continue;
                }
                for area in &section.areas {
                    for item in &area.items {
                        widgets::surface(ui, widgets::Surface::Card, 14.0, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                widgets::tag(
                                    ui,
                                    &section.kind.to_uppercase(),
                                    theme::tokens().raise,
                                    theme::tokens().accent_hi,
                                );
                                if !area.name.is_empty() {
                                    ui.label(theme::faint(&area.name));
                                }
                            });
                            ui.label(item);
                        });
                        ui.add_space(4.0);
                    }
                }
            }
        }
    }
}

fn official(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        let (text, fill_color, ink) = match app.official.as_ref().map(|o| o.network.lobby.as_str())
        {
            Some("open") => (t.lobby_open, theme::tokens().raise, theme::tokens().ok),
            Some("starting") => (
                t.lobby_starting,
                theme::tokens().raise,
                theme::tokens().accent_hi,
            ),
            Some(_) => (t.lobby_asleep, theme::tokens().raise, theme::tokens().muted),
            None if app.official_error => (
                t.hub_unreachable,
                theme::danger_surface(),
                theme::tokens().danger,
            ),
            None => ("…", theme::tokens().raise, theme::tokens().muted),
        };
        widgets::tag(ui, text, fill_color, ink);
    });
    ui.label(theme::heading(t.official_title));
    let commit = app
        .official
        .as_ref()
        .and_then(|o| o.version.as_ref())
        .and_then(|v| v.commit.clone());
    ui.label(theme::dim(match &commit {
        Some(c) => fill(t.official_runs, &[&c[..c.len().min(9)]]),
        None => t.official_subtitle.to_string(),
    }));
    if let Some(o) = &app.official {
        ui.label(theme::faint(fill(
            t.players_games,
            &[&o.network.players.to_string(), &o.network.games.to_string()],
        )));
    }
    ui.add_space(12.0);

    let hash = app.official_hash();
    let matching = hash.and_then(|h| app.index.as_ref().and_then(|i| i.speaking(h)).cloned());
    widgets::surface(ui, widgets::Surface::Card, 14.0, |ui| {
        ui.set_width(ui.available_width());
        match (&app.official, hash, &matching) {
            (Some(_), Some(_), Some(build)) => {
                ui.label(
                    RichText::new(fill(t.official_plays_with, &[&build.version]))
                        .size(17.0)
                        .strong(),
                );
                ui.label(theme::dim(state_of(app, &build.version)));
            }
            (Some(_), Some(_), None) => {
                ui.label(RichText::new(t.no_build_for_official).color(theme::tokens().danger));
            }
            (Some(_), None, _) => {
                ui.label(theme::dim(t.official_version_unknown));
            }
            (None, _, _) => {
                ui.label(theme::dim(if app.official_error {
                    t.hub_unreachable
                } else {
                    "…"
                }));
            }
        }
        ui.add_space(8.0);
        let official_id = app
            .config
            .installations
            .iter()
            .find(|i| i.track == Track::Official)
            .map(|i| i.id.clone());
        ui.horizontal(|ui| {
            match &official_id {
                Some(id) => {
                    if ui.add(widgets::Button::accent(t.join_official)).clicked() {
                        app.play(&ctx, id);
                    }
                }
                None => {
                    if ui
                        .add(widgets::Button::new(t.add_official_installation))
                        .clicked()
                    {
                        let defaults = crate::config::Config::default();
                        if let Some(official) = defaults
                            .installations
                            .into_iter()
                            .find(|i| i.track == Track::Official)
                        {
                            app.config.installations.push(official);
                            app.save();
                        }
                    }
                }
            }
            if ui.add(widgets::Button::new(t.refresh)).clicked() {
                app.refresh_official(&ctx);
            }
        });
        ui.label(theme::faint(t.official_how));
    });

    ui.add_space(12.0);
    ui.label(
        RichText::new(t.your_versions_and_server)
            .size(17.0)
            .strong(),
    );
    let installed = app.installed.clone();
    if installed.is_empty() {
        ui.label(theme::faint(t.no_version_installed));
    }
    for version in installed {
        let build = app.build(&version);
        let own = build
            .as_ref()
            .and_then(|b| b.protocol.as_ref())
            .and_then(|p| p.hash_value());
        let (mark, color, why) = match (hash, own) {
            (Some(server), Some(own)) if server == own => {
                ("✔", theme::tokens().ok, t.same_protocol)
            }
            (Some(_), Some(_)) => ("✖", theme::tokens().danger, t.other_protocol),
            _ => ("?", theme::tokens().muted, t.official_unknown),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(mark).color(color).strong());
            ui.label(RichText::new(&version).strong());
            ui.label(theme::faint(why));
        });
    }
}

fn settings(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    ui.label(theme::heading(t.nav_settings));
    ui.add_space(8.0);
    let before = app.config.settings.clone();
    let s = &mut app.config.settings;

    widgets::surface(ui, widgets::Surface::Card, 14.0, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(t.group_general).size(16.0).strong());
        ui.horizontal(|ui| {
            ui.label(t.language);
            egui::ComboBox::from_id_salt("language")
                .selected_text(match s.language {
                    None => t.language_system,
                    Some(crate::config::Language::English) => "English",
                    Some(crate::config::Language::French) => "Français",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.language, None, t.language_system);
                    ui.selectable_value(
                        &mut s.language,
                        Some(crate::config::Language::English),
                        "English",
                    );
                    ui.selectable_value(
                        &mut s.language,
                        Some(crate::config::Language::French),
                        "Français",
                    );
                });
        });
        ui.horizontal(|ui| {
            ui.label(t.after_launch);
            use crate::config::AfterLaunch;
            ui.radio_value(&mut s.after_launch, AfterLaunch::KeepOpen, t.keep_open);
            ui.radio_value(&mut s.after_launch, AfterLaunch::Minimize, t.minimize);
            ui.radio_value(&mut s.after_launch, AfterLaunch::Close, t.close);
        });
    });
    ui.add_space(6.0);
    widgets::surface(ui, widgets::Surface::Card, 14.0, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(t.group_installations).size(16.0).strong());
        widgets::check(ui, &mut s.share_settings, t.share_settings);
        ui.label(theme::faint(t.share_settings_hint));
    });
    ui.add_space(6.0);
    widgets::surface(ui, widgets::Surface::Card, 14.0, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(t.group_updates).size(16.0).strong());
        widgets::check(ui, &mut s.check_updates, t.check_updates);
        widgets::check(ui, &mut s.prefetch_nightly, t.prefetch_nightly);
        ui.label(theme::faint(t.prefetch_nightly_hint));
        widgets::check(ui, &mut s.prune_unused, t.prune_unused);
    });
    ui.add_space(6.0);
    widgets::surface(ui, widgets::Surface::Card, 14.0, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(t.group_folders).size(16.0).strong());
        ui.horizontal(|ui| {
            if ui
                .add(widgets::Button::new(t.open_launcher_folder))
                .clicked()
            {
                let _ = std::fs::create_dir_all(&app.layout.home);
                let _ = open::that(&app.layout.home);
            }
            if ui.add(widgets::Button::new(t.open_logs)).clicked() {
                let _ = std::fs::create_dir_all(app.layout.logs());
                let _ = open::that(app.layout.logs());
            }
            if ui.add(widgets::Button::new(t.open_backups)).clicked() {
                let _ = std::fs::create_dir_all(app.layout.backups());
                let _ = open::that(app.layout.backups());
            }
        });
        ui.label(theme::faint(app.layout.home.display().to_string()));
    });

    if app.config.settings.language != before.language {
        app.t = i18n::texts(app.config.settings.language);
    }
    if app.config.settings.prefetch_nightly && !before.prefetch_nightly {
        app.after_index(&ctx);
    }
    if format!("{:?}", app.config.settings) != format!("{before:?}") {
        app.save();
    }
    ui.add_space(12.0);
    let read = app
        .index_read
        .map(|at| {
            fill(
                t.index_read_ago,
                &[&(at.elapsed().as_secs() / 60).to_string()],
            )
        })
        .unwrap_or_default();
    ui.label(theme::faint(format!(
        "{} {} · {read}",
        t.launcher,
        selfupdate::VERSION
    )));
}

pub fn toast(app: &mut App, ctx: &egui::Context) {
    let Some(toast) = &app.toast else { return };
    if std::time::Instant::now() > toast.until {
        app.toast = None;
        return;
    }
    egui::Area::new(egui::Id::unique("toast"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(106.0, -120.0))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(if toast.error {
                    theme::danger_surface()
                } else {
                    theme::tokens().raise
                })
                .stroke(Stroke::new(1.0, theme::tokens().bevel_hi))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(&toast.text)
                            .color(if toast.error {
                                theme::tokens().danger
                            } else {
                                theme::tokens().text
                            })
                            .font(FontId::proportional(14.0)),
                    );
                });
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
}

/// What the official server needs: the version of the index that speaks its protocol, or why
/// none is known.
pub fn official_build_line(app: &App) -> String {
    let t = app.t;
    let hash = app.official_hash();
    let matching = hash.and_then(|h| app.index.as_ref().and_then(|i| i.speaking(h)));
    match (&app.official, hash, matching) {
        (Some(_), Some(_), Some(build)) => fill(t.official_plays_with, &[&build.version]),
        (Some(_), Some(_), None) => t.no_build_for_official.into(),
        (Some(_), None, _) => t.official_version_unknown.into(),
        (None, _, _) if app.official_error => t.hub_unreachable.into(),
        (None, _, _) => "…".into(),
    }
}
