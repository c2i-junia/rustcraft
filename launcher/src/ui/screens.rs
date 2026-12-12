//! The screens but home: the installations as cards, the versions as strata, what is new, and
//! the settings.

use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Label, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, UiBuilder,
};

use super::{
    assets, home,
    theme::{self, tokens},
    widgets::{self, Button, Surface, TagKind},
    App, Dialog, Screen,
};
use crate::{
    config::{Image, Installation, Track, Worlds},
    i18n::{self, fill},
    index::{compare_versions, Build, Channel},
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

/// The screens but home. Those of lists scroll as a whole; Versions and What's new keep a
/// column in place and scroll the other.
pub fn show(app: &mut App, ui: &mut Ui, screen: Screen) {
    match screen {
        Screen::Versions => versions(app, ui),
        Screen::News => news(app, ui),
        Screen::Installations | Screen::Settings => {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if screen == Screen::Settings {
                        settings(app, ui)
                    } else {
                        installations(app, ui)
                    }
                });
        }
        Screen::Play => {}
    }
}

/// The title of a screen, what stands at its right, and the line under it.
fn header(ui: &mut Ui, title: &str, intro: Option<&str>, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(theme::heading(title));
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    if let Some(intro) = intro {
        ui.label(theme::dim(intro));
    }
    ui.add_space(10.0);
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

pub fn track_label(app: &App, track: &Track) -> String {
    let t = app.t;
    match track {
        Track::Stable => t.track_stable.into(),
        Track::Nightly => t.track_nightly.into(),
        Track::Fixed(v) => fill(t.track_fixed, &[v]),
        Track::Official => t.track_official.into(),
    }
}

fn track_tag(installation: &Installation, version: Option<&str>) -> TagKind {
    match installation.track {
        Track::Official => TagKind::Official,
        Track::Nightly => TagKind::Nightly,
        Track::Stable => TagKind::Stable,
        Track::Fixed(_) if version.is_some_and(|v| v.contains("nightly")) => TagKind::Nightly,
        Track::Fixed(_) => TagKind::Plain,
    }
}

/// The cards of a grid: how many go in a row of `width`, and how wide each is.
fn grid_columns(width: f32, smallest: f32, gap: f32) -> (usize, f32) {
    let columns = (((width + gap) / (smallest + gap)).floor() as usize).max(1);
    let card = (width - gap * (columns as f32 - 1.0)) / columns as f32;
    (columns, card)
}

const CARD_HEIGHT: f32 = 272.0;
const PICTURE_HEIGHT: f32 = 104.0;

fn installations(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    let unused = app.unused_versions().len();
    let has_official = app
        .config
        .installations
        .iter()
        .any(|i| i.track == Track::Official);
    let mut prune = false;
    let mut add_official = false;
    header(ui, t.nav_installations, Some(t.installations_intro), |ui| {
        if unused > 0 {
            prune = ui
                .add(Button::new(fill(t.remove_unused, &[&unused.to_string()])))
                .clicked();
        }
        if !has_official {
            add_official = ui.add(Button::new(t.add_official_installation)).clicked();
        }
    });
    if prune {
        let removed = app.prune();
        app.info(fill(t.removed_versions, &[&removed.to_string()]));
    }
    if add_official {
        if let Some(id) = app.add_official_installation() {
            app.config.selected = Some(id);
            app.save();
            app.refresh_official(ui.ctx());
        }
    }

    let gap = 16.0;
    let (columns, width) = grid_columns(ui.available_width(), 230.0, gap);
    let list = app.config.installations.clone();
    let cards = list.len() + 1;
    for row in 0..cards.div_ceil(columns) {
        let (line, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), CARD_HEIGHT), Sense::hover());
        for column in 0..columns {
            let n = row * columns + column;
            if n >= cards {
                break;
            }
            let rect = Rect::from_min_size(
                line.min + vec2(column as f32 * (width + gap), 0.0),
                vec2(width, CARD_HEIGHT),
            );
            match list.get(n) {
                Some(installation) => installation_card(app, ui, installation, rect),
                None => new_card(app, ui, rect),
            }
        }
        ui.add_space(gap);
    }

    let disk: u64 = app
        .installed
        .iter()
        .map(|v| install::size_of(&app.layout.version(v)))
        .sum();
    ui.label(theme::faint(fill(
        t.versions_on_disk,
        &[
            &app.installed.len().to_string(),
            &theme::size(disk, app.french()),
        ],
    )));
}

/// An installation as a card: its picture (a click chooses it and opens home), what it runs,
/// where its worlds are, and its actions.
fn installation_card(app: &mut App, ui: &mut Ui, installation: &Installation, rect: Rect) {
    let t = app.t;
    let k = tokens();
    let ctx = ui.ctx().clone();
    let version = app.version_of(&installation.id);
    let folder = app.config.game_folder(&app.layout, installation);
    let worlds = crate::worlds::scan(&folder).len();
    let chosen = app.selected() == installation.id;
    let running = app.game_of(&installation.id).is_some();

    ui.painter()
        .add(widgets::surface_shape(rect, Surface::Card));
    let picture = Rect::from_min_size(
        rect.min + vec2(k.bevel_width, k.bevel_width),
        vec2(rect.width() - 2.0 * k.bevel_width, PICTURE_HEIGHT),
    );
    let open = ui.interact(
        picture,
        ui.scope_id().with(("card", &installation.id)),
        Sense::click(),
    );
    cover(ui, installation.image, picture, 0);
    home::gradient(
        ui.painter(),
        picture,
        Color32::BLACK,
        &[(0.0, 0.0), (0.55, 0.0), (1.0, 0.55)],
    );
    if open.hovered() {
        ui.painter()
            .rect_filled(picture, 0.0, theme::alpha(Color32::WHITE, 0.06));
    }
    if running {
        let galley = ui.painter().layout_no_wrap(
            t.playing_short.to_string(),
            FontId::proportional(11.5),
            k.text,
        );
        let tag = Rect::from_min_size(
            picture.left_top() + vec2(6.0, 6.0),
            galley.size() + vec2(10.0, 4.0),
        );
        ui.painter()
            .rect_filled(tag, 0.0, theme::mix(k.panel, k.ok, 0.45));
        ui.painter()
            .galley(tag.min + vec2(5.0, 2.0), galley, k.text);
    }
    if open.on_hover_text(t.choose_and_open).clicked() {
        app.config.selected = Some(installation.id.clone());
        app.screen = Screen::Play;
        app.save();
    }

    let body = Rect::from_min_max(
        pos2(rect.left() + 12.0, picture.bottom() + 8.0),
        pos2(rect.right() - 12.0, rect.bottom() - 10.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.set_clip_rect(body.expand(4.0));
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add(Label::new(RichText::new(&installation.name).size(16.0).color(k.text)).truncate());
        let state = version
            .as_deref()
            .map(|v| format!("{v} · {}", state_of(app, v)))
            .unwrap_or_else(|| t.no_version_for_installation.into());
        ui.add(Label::new(theme::dim(state).size(13.0)).truncate());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            widgets::kind_tag(
                ui,
                track_label(app, &installation.track),
                track_tag(installation, version.as_deref()),
            );
            if version.as_ref().is_some_and(|v| app.installed.contains(v)) {
                widgets::kind_tag(ui, t.installed, TagKind::Good);
            }
        });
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
        let worlds_line = format!(
            "{} · {}",
            fill(t.worlds_in, &[&where_]),
            fill(t.worlds_count, &[&worlds.to_string()]),
        );
        ui.add(Label::new(theme::faint(&worlds_line)).truncate())
            .on_hover_text(&worlds_line);
        ui.add(Label::new(theme::faint(last)).truncate());

        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let play = Button::accent(if running {
                    t.playing_short
                } else {
                    t.play_short
                })
                .small();
                if ui.add_enabled(!running, play).clicked() {
                    app.play(&ctx, &installation.id);
                }
                if ui.add(Button::new(t.modify).small()).clicked() {
                    app.dialog = Some(Dialog::Edit(super::dialogs::Draft::edit(app, installation)));
                }
                let more = ui.add(Button::new(t.more).small());
                egui::Popup::menu(&more)
                    .show(|ui| more_actions(app, ui, installation, version.as_deref(), &folder));
            });
        });
    });
    if chosen {
        ui.painter().rect_stroke(
            rect.expand(k.bevel_width),
            0.0,
            Stroke::new(3.0, k.accent),
            StrokeKind::Outside,
        );
    }
}

/// The actions of an installation that its card has no room for.
fn more_actions(
    app: &mut App,
    ui: &mut Ui,
    installation: &Installation,
    version: Option<&str>,
    folder: &std::path::Path,
) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    let row = vec2(230.0, 30.0);
    ui.spacing_mut().item_spacing.y = 4.0;
    if ui
        .add(Button::new(t.open_folder).left().min_size(row))
        .clicked()
    {
        let _ = std::fs::create_dir_all(folder);
        let _ = open::that(folder);
    }
    if ui
        .add(Button::new(t.duplicate).left().min_size(row))
        .clicked()
    {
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
    if let Some(v) = version.filter(|v| app.installed.iter().any(|i| i == v)) {
        if ui.add(Button::new(t.repair).left().min_size(row)).clicked() {
            if app.games.iter().any(|g| g.version == v) {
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
            .add(Button::danger(t.delete_ellipsis).left().min_size(row))
            .clicked()
    {
        app.dialog = Some(Dialog::Delete(super::dialogs::Delete {
            id: installation.id.clone(),
            worlds_too: false,
        }));
    }
}

/// The card that makes a new installation.
fn new_card(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = app.t;
    let k = tokens();
    let response = ui.interact(rect, ui.scope_id().with("new-installation"), Sense::click());
    let painter = ui.painter();
    let ring = if response.hovered() {
        k.accent
    } else {
        theme::mix(k.slot, k.bevel_hi, 0.45)
    };
    if response.hovered() {
        painter.rect_filled(rect, 0.0, theme::alpha(k.slot, 0.6));
    }
    painter.rect_stroke(rect, 0.0, Stroke::new(2.0, ring), StrokeKind::Inside);
    let center = rect.center();
    painter.text(
        center - vec2(0.0, 26.0),
        Align2::CENTER_CENTER,
        "+",
        theme::pixel_font(40.0),
        k.accent,
    );
    painter.text(
        center + vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        t.new_installation_card,
        FontId::proportional(15.0),
        k.text,
    );
    painter.text(
        center + vec2(0.0, 34.0),
        Align2::CENTER_CENTER,
        t.new_installation_hint,
        FontId::proportional(12.5),
        k.muted,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, t.new_installation_card)
    });
    if response.clicked() {
        app.dialog = Some(Dialog::Edit(super::dialogs::Draft::new(app)));
    }
}

/// Every build the launcher knows: those of the index, and those installed it no longer lists.
/// The newest first.
fn all_builds(app: &App) -> Vec<Build> {
    let mut builds: Vec<Build> = app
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
        .collect();
    builds.sort_by(|a, b| compare_versions(&b.version, &a.version));
    builds
}

/// Whether `build` can join the official server: `None` while its protocol is unknown.
fn joins_official(app: &App, build: &Build) -> Option<bool> {
    let server = app.official_hash()?;
    let own = build.protocol.as_ref().and_then(|p| p.hash_value())?;
    Some(server == own)
}

fn versions(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    let loading = app.index_loading();
    let mut refresh = false;
    let mut installed_only = app.versions_installed_only;
    header(ui, t.nav_versions, Some(t.versions_intro), |ui| {
        if loading {
            ui.label(theme::faint(t.reading_index));
        } else {
            refresh = ui.add(Button::new(t.refresh)).clicked();
        }
        ui.add_space(8.0);
        widgets::check(ui, &mut installed_only, t.installed_only);
    });
    app.versions_installed_only = installed_only;
    if refresh {
        app.refresh_index(&ctx);
    }
    if let Some(error) = &app.index_error {
        ui.label(theme::danger(format!("{}: {error}", t.index_unreachable)));
    }

    let builds: Vec<Build> = all_builds(app)
        .into_iter()
        .filter(|b| !app.versions_installed_only || app.installed.contains(&b.version))
        .collect();
    let selected = app
        .versions_selected
        .clone()
        .filter(|v| builds.iter().any(|b| &b.version == v))
        .or_else(|| {
            app.version_of(&app.selected())
                .filter(|v| builds.iter().any(|b| &b.version == v))
        })
        .or_else(|| builds.first().map(|b| b.version.clone()));

    let area = ui.available_rect_before_wrap();
    let detail_width = 340.0_f32.min(area.width() * 0.45);
    let gap = 18.0;
    let layers = Rect::from_min_max(
        area.min,
        pos2(area.right() - detail_width - gap, area.bottom()),
    );
    let detail = Rect::from_min_max(pos2(layers.right() + gap, area.top()), area.max);
    ui.allocate_rect(area, Sense::hover());

    ui.painter()
        .add(widgets::surface_shape(layers, Surface::Card));
    let inside = layers.shrink(tokens().bevel_width);
    let mut clicked = None;
    ui.scope_builder(UiBuilder::new().max_rect(inside), |ui| {
        ui.set_clip_rect(inside);
        egui::ScrollArea::vertical()
            .id_salt("strata")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut stables = 0;
                for (n, build) in builds.iter().enumerate() {
                    let depth = stables;
                    if build.channel == Channel::Stable {
                        stables += 1;
                    }
                    let chosen = selected.as_deref() == Some(build.version.as_str());
                    if stratum(app, ui, build, n, depth, chosen).clicked() {
                        clicked = Some(build.version.clone());
                    }
                }
                bedrock(ui, stables);
                if builds.is_empty() {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.label(theme::dim(t.no_versions));
                    });
                }
            });
    });
    if clicked.is_some() {
        app.versions_selected = clicked;
    }

    let Some(build) = selected.and_then(|v| builds.into_iter().find(|b| b.version == v)) else {
        return;
    };
    ui.scope_builder(UiBuilder::new().max_rect(detail), |ui| {
        egui::ScrollArea::vertical()
            .id_salt("version-detail")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                widgets::surface(ui, Surface::Raised, 16.0, |ui| {
                    ui.set_width(ui.available_width());
                    version_detail(app, ui, &build);
                });
            });
    });
}

/// The colour of a layer: stables are stone, darker the deeper they lie; nightlies are dirt,
/// of a shade that changes from night to night.
fn stratum_color(build: &Build, n: usize, depth: usize) -> Color32 {
    let k = tokens();
    match build.channel {
        Channel::Stable => theme::mix(
            k.earth(3),
            k.bevel_lo,
            (0.05 + depth as f32 * 0.12).min(0.7),
        ),
        Channel::Nightly => {
            let shade = [0.0, 0.1, 0.04, 0.16][n % 4];
            theme::mix(k.earth(1), k.bevel_lo, shade)
        }
    }
}

/// A build as a layer of the ground: a thick one for a stable, a thin one for a nightly.
fn stratum(
    app: &App,
    ui: &mut Ui,
    build: &Build,
    n: usize,
    depth: usize,
    chosen: bool,
) -> egui::Response {
    let t = app.t;
    let k = tokens();
    let stable = build.channel == Channel::Stable;
    let height = if stable { 50.0 } else { 26.0 };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &build.version)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    let color = stratum_color(build, n, depth);
    painter.rect_filled(rect, 0.0, color);
    grain(painter, rect, theme::mix(color, Color32::BLACK, 0.22));
    // Grass grows over the newest layer
    if n == 0 {
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(rect.width(), 5.0)),
            0.0,
            k.earth(0),
        );
    }
    painter.rect_filled(
        Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max),
        0.0,
        theme::alpha(Color32::BLACK, 0.45),
    );
    if response.hovered() {
        painter.rect_filled(rect, 0.0, theme::alpha(Color32::WHITE, 0.07));
    }

    let middle = rect.center().y + if n == 0 { 2.0 } else { 0.0 };
    let font = theme::pixel_font(if stable { 16.0 } else { 13.0 });
    let name = painter.layout_no_wrap(build.version.clone(), font, k.text);
    let at = pos2(rect.left() + 14.0, middle - name.size().y / 2.0);
    painter.galley(at + vec2(1.0, 1.0), name.clone(), Color32::BLACK);
    let name_width = name.size().x;
    painter.galley(at, name, k.text);
    let kind = if stable { t.tab_stable } else { t.tab_nightly };
    painter.text(
        pos2(at.x + name_width + 12.0, middle),
        Align2::LEFT_CENTER,
        format!("{kind} · {}", build.day()),
        FontId::proportional(12.5),
        theme::alpha(Color32::WHITE, 0.8),
    );

    let mut marks = Vec::new();
    if let Some(download) = app.download_of(&build.version) {
        marks.push(format!(
            "{} {:.0} %",
            t.downloading,
            download.progress.fraction() * 100.0
        ));
    } else if app.installed.contains(&build.version) {
        marks.push(t.installed.to_string());
    }
    if joins_official(app, build) == Some(true) {
        marks.push(t.official_short.to_string());
    }
    if !marks.is_empty() {
        let galley = painter.layout_no_wrap(marks.join(" · "), FontId::proportional(12.0), k.text);
        let tag = Rect::from_min_size(
            pos2(
                rect.right() - 12.0 - galley.size().x - 14.0,
                middle - galley.size().y / 2.0 - 2.0,
            ),
            galley.size() + vec2(14.0, 4.0),
        );
        painter.rect_filled(tag, 0.0, theme::alpha(Color32::BLACK, 0.45));
        painter.galley(tag.min + vec2(7.0, 2.0), galley, k.text);
    }
    if chosen {
        painter.rect_stroke(rect, 0.0, Stroke::new(3.0, k.accent), StrokeKind::Inside);
    }
    response
}

/// The grain of the rock over `rect`: dots in rows, each row shifted.
fn grain(painter: &egui::Painter, rect: Rect, dot: Color32) {
    let mut y = rect.top() + 3.0;
    let mut row = 0;
    while y < rect.bottom() - 2.0 {
        let mut x = rect.left() + if row % 2 == 0 { 3.0 } else { 7.5 };
        while x < rect.right() - 2.0 {
            painter.rect_filled(Rect::from_min_size(pos2(x, y), vec2(2.0, 2.0)), 0.0, dot);
            x += 9.0;
        }
        y += 7.0;
        row += 1;
    }
}

/// The rock under the oldest layer, down to the bottom of the column.
fn bedrock(ui: &mut Ui, depth: usize) {
    let k = tokens();
    let height = ui.available_height();
    if height < 2.0 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let color = theme::mix(k.earth(3), k.bevel_lo, (0.2 + depth as f32 * 0.12).min(0.8));
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, color);
    grain(painter, rect, theme::mix(color, Color32::BLACK, 0.3));
}

/// A row of the detail of a version: what, then its value, wrapped.
fn fact(ui: &mut Ui, key: &str, value: RichText) {
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(96.0, 18.0), Layout::left_to_right(Align::Min), |ui| {
            ui.set_min_width(96.0);
            ui.label(theme::faint(key));
        });
        ui.add(Label::new(value).wrap());
    });
}

/// What the worlds of the chosen installation become under `build`.
fn world_format_line(app: &App, build: &Build) -> String {
    let t = app.t;
    let Some(format) = build.world_format else {
        return t.format_unknown.into();
    };
    let name = fill(t.format_n, &[&format.to_string()]);
    let id = app.selected();
    let current = app
        .version_of(&id)
        .filter(|v| *v != build.version)
        .and_then(|v| app.build(&v))
        .and_then(|b| b.world_format);
    let installation = app
        .config
        .get(&id)
        .map(|i| i.name.clone())
        .unwrap_or_default();
    match current {
        Some(theirs) if format > theirs => fill(t.world_format_newer, &[&name, &installation]),
        Some(theirs) if format < theirs => fill(t.world_format_older, &[&name, &installation]),
        Some(_) => fill(t.world_format_same, &[&name, &installation]),
        None => name,
    }
}

/// The detail of the chosen layer: what it is, whether it joins the official server, what it
/// does to the worlds, and what can be done with it.
fn version_detail(app: &mut App, ui: &mut Ui, build: &Build) {
    let t = app.t;
    let k = tokens();
    let ctx = ui.ctx().clone();
    let french = app.french();
    let width = ui.available_width();
    let mut size = 28.0;
    while size > 14.0
        && ui
            .painter()
            .layout_no_wrap(build.version.clone(), theme::pixel_font(size), k.text)
            .size()
            .x
            > width
    {
        size -= 2.0;
    }
    ui.label(theme::pixel_text(&build.version, size).color(k.text));
    let stable = build.channel == Channel::Stable;
    widgets::kind_tag(
        ui,
        if stable { t.tab_stable } else { t.tab_nightly },
        if stable {
            TagKind::Stable
        } else {
            TagKind::Nightly
        },
    );
    ui.add_space(8.0);
    ui.spacing_mut().item_spacing.y = 6.0;
    fact(
        ui,
        t.built,
        RichText::new(
            build
                .built_at
                .replace('T', " ")
                .trim_end_matches('Z')
                .to_string(),
        ),
    );
    fact(
        ui,
        t.commit,
        RichText::new(build.short_commit()).monospace(),
    );
    if let Some(file) = build.file() {
        fact(ui, t.size, RichText::new(theme::size(file.size, french)));
    }
    if let Some(protocol) = &build.protocol {
        fact(ui, t.protocol, RichText::new(protocol.id.to_string()));
    }
    let official = match joins_official(app, build) {
        Some(true) => RichText::new(t.joins_official).color(k.ok),
        Some(false) => RichText::new(t.not_official).color(k.muted),
        None => RichText::new(t.official_unknown).color(k.muted),
    };
    fact(ui, t.nav_official, official);
    fact(
        ui,
        t.world_format,
        RichText::new(world_format_line(app, build)),
    );
    match home::under_way(app, &build.version) {
        Some(under) => {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(96.0, 18.0),
                    Layout::left_to_right(Align::Min),
                    |ui| {
                        ui.set_min_width(96.0);
                        ui.label(theme::faint(t.download_state));
                    },
                );
                let (chunk, _) = ui.allocate_exact_size(vec2(64.0, 32.0), Sense::hover());
                home::paint_chunk(ui.painter(), chunk, under.laid());
                ui.label(format!(
                    "{:.0} % · {}/s",
                    under.fraction * 100.0,
                    theme::size(under.speed as u64, french)
                ));
            });
        }
        None => fact(
            ui,
            t.download_state,
            RichText::new(state_of(app, &build.version)),
        ),
    }
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        let installed = app.installed.contains(&build.version);
        if app.download_of(&build.version).is_some() {
            if ui.add(Button::new(t.cancel)).clicked() {
                app.cancel_download(&build.version);
            }
        } else if installed {
            let used = app.games.iter().any(|g| g.version == build.version);
            if ui.add_enabled(!used, Button::danger(t.delete)).clicked() {
                let _ = install::remove(&app.layout, &build.version);
                app.installed = install::installed(&app.layout);
            }
        } else if build.file().is_some() && ui.add(Button::accent(t.install)).clicked() {
            app.download(&ctx, &build.version, None, false);
        }
        if ui.add(Button::new(t.pin)).clicked() {
            let name = build.version.clone();
            let id = app.config.new_id(&name);
            app.config.installations.push(Installation {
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
        if build.notes_url.is_some() && ui.add(Button::new(t.notes_of_version)).clicked() {
            app.news_version = Some(build.version.clone());
            app.news_kind = None;
            app.screen = Screen::News;
        }
        if let Some(page) = &build.page_url {
            if ui.add(Button::new(t.github_page)).clicked() {
                let _ = open::that(page);
            }
        }
    });
    ui.add_space(10.0);
    ui.label(theme::faint(t.strata_hint));
}

fn news(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    let k = tokens();
    let ctx = ui.ctx().clone();
    let builds: Vec<Build> = all_builds(app)
        .into_iter()
        .filter(|b| b.notes_url.is_some())
        .collect();
    let current = app
        .news_version
        .clone()
        .filter(|v| builds.iter().any(|b| &b.version == v))
        .or_else(|| {
            app.version_of(&app.selected())
                .filter(|v| builds.iter().any(|b| &b.version == v))
        })
        .or_else(|| builds.first().map(|b| b.version.clone()));
    let Some(at) = current.and_then(|v| builds.iter().position(|b| b.version == v)) else {
        header(ui, t.nav_news, None, |_| {});
        ui.label(theme::dim(if app.index_loading() {
            t.reading_index
        } else {
            t.no_notes
        }));
        return;
    };
    let build = builds[at].clone();

    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    let picture_width = (area.width() * 0.4).min(440.0);
    let picture = Rect::from_min_size(area.min, vec2(picture_width, area.height()));
    let text = Rect::from_min_max(pos2(picture.right() + 24.0, area.top()), area.max);
    let image = app
        .config
        .get(&app.selected())
        .map(|i| i.image)
        .unwrap_or_default();
    ui.painter()
        .rect_filled(picture.expand(tokens().bevel_width), 0.0, k.bevel_hi);
    cover(ui, image, picture, 0);
    home::gradient(
        ui.painter(),
        picture,
        Color32::BLACK,
        &[(0.0, 0.0), (0.6, 0.0), (1.0, 0.7)],
    );
    ui.painter().text(
        picture.left_bottom() + vec2(16.0, -16.0),
        Align2::LEFT_BOTTOM,
        &build.version,
        theme::pixel_font(16.0),
        k.text,
    );

    let title = match build.channel {
        Channel::Nightly => fill(t.news_of_nightly, &[&build.day()]),
        Channel::Stable => fill(t.news_of_version, &[&build.version]),
    };
    let mut go = None;
    ui.scope_builder(UiBuilder::new().max_rect(text), |ui| {
        egui::ScrollArea::vertical()
            .id_salt("news")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(Label::new(theme::pixel_text(&title, 28.0).color(k.text)).wrap());
                ui.label(theme::faint(format!("{} · {}", build.version, build.day())));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui
                        .add_enabled(at + 1 < builds.len(), Button::new(t.older_notes).small())
                        .clicked()
                    {
                        go = Some(at + 1);
                    }
                    if ui
                        .add_enabled(at > 0, Button::new(t.newer_notes).small())
                        .clicked()
                    {
                        go = at.checked_sub(1);
                    }
                    let all = ui.add(Button::new(t.all_versions).small());
                    egui::Popup::menu(&all).show(|ui| {
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for (n, other) in builds.iter().enumerate() {
                                    let row = Button::new(&other.version)
                                        .small()
                                        .left()
                                        .min_size(vec2(240.0, 26.0))
                                        .selected(n == at);
                                    if ui.add(row).clicked() {
                                        go = Some(n);
                                    }
                                }
                            });
                    });
                });
                ui.add_space(8.0);
                news_body(app, ui, &ctx, &build);
            });
    });
    if let Some(n) = go.and_then(|n| builds.get(n)) {
        app.news_version = Some(n.version.clone());
        app.news_kind = None;
    }
}

/// The notes of `build`: a warning when its protocol changed, its kinds to filter by, and its
/// points, area by area.
fn news_body(app: &mut App, ui: &mut Ui, ctx: &egui::Context, build: &Build) {
    let t = app.t;
    let k = tokens();
    // A build of another protocol than the one before it joins other servers
    let previous = app.index.as_ref().and_then(|i| {
        i.versions
            .iter()
            .filter(|b| b.channel == build.channel)
            .find(|b| compare_versions(&b.version, &build.version).is_lt())
            .cloned()
    });
    if let (Some(previous), Some(protocol)) = (&previous, &build.protocol) {
        if previous
            .protocol
            .as_ref()
            .is_some_and(|p| p.hash != protocol.hash)
        {
            widgets::surface(ui, Surface::Danger, 12.0, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::danger(t.protocol_changed));
            });
            ui.add_space(8.0);
        }
    }
    match app.notes_of(ctx, build).cloned() {
        None => {
            ui.label(theme::faint(t.reading_notes));
        }
        Some(Err(e)) => {
            ui.label(theme::danger(format!("{}: {e}", t.notes_unreachable)));
        }
        Some(Ok(notes)) => {
            if !notes.introduction.is_empty() {
                ui.label(theme::dim(&notes.introduction));
                ui.add_space(6.0);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let all = Button::new(fill(t.all_count, &[&notes.items().to_string()]))
                    .small()
                    .selected(app.news_kind.is_none());
                if ui.add(all).clicked() {
                    app.news_kind = None;
                }
                for section in &notes.sections {
                    let count: usize = section.areas.iter().map(|a| a.items.len()).sum();
                    let chosen = app.news_kind.as_deref() == Some(section.kind.as_str());
                    let button = Button::new(format!("{} ({count})", section.kind))
                        .small()
                        .selected(chosen);
                    if ui.add(button).clicked() {
                        app.news_kind = Some(section.kind.clone());
                    }
                }
            });
            ui.add_space(10.0);
            for section in &notes.sections {
                if app.news_kind.as_ref().is_some_and(|k| k != &section.kind) {
                    continue;
                }
                for area in &section.areas {
                    ui.horizontal(|ui| {
                        widgets::tag(ui, section.kind.to_uppercase(), k.raise, k.accent_hi);
                        if !area.name.is_empty() {
                            ui.label(theme::pixel_text(&area.name, 13.0).color(k.muted));
                        }
                    });
                    ui.add_space(2.0);
                    for item in &area.items {
                        ui.horizontal_top(|ui| {
                            let (square, _) =
                                ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
                            let dot =
                                Rect::from_min_size(square.min + vec2(2.0, 6.0), vec2(7.0, 7.0));
                            ui.painter().rect_filled(dot, 0.0, k.accent);
                            ui.add(Label::new(RichText::new(item).color(k.text)).wrap());
                        });
                    }
                    ui.add_space(10.0);
                }
            }
        }
    }
}

/// A tile of the settings, `width` wide.
fn tile(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
        widgets::surface(ui, Surface::Raised, 12.0, |ui| {
            ui.set_width(width - 24.0);
            ui.set_min_height(34.0);
            add(ui);
        });
    });
}

/// A setting that is on or off: its name, what it does, and its lever.
fn lever_tile(ui: &mut Ui, width: f32, on: &mut bool, title: &str, hint: Option<&str>) {
    tile(ui, width, |ui| {
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.vertical(|ui| {
                ui.set_width(width - 24.0 - 64.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                if hint.is_none() {
                    // A name alone stands level with the lever
                    ui.add_space(4.0);
                }
                ui.add(Label::new(RichText::new(title).color(tokens().text)).wrap());
                if let Some(hint) = hint {
                    ui.add(Label::new(theme::faint(hint)).wrap());
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::lever(ui, on, title);
            });
        });
    });
}

/// A setting that takes one of a few values: its name and a button per value.
fn choice_tile<T: PartialEq + Copy>(
    ui: &mut Ui,
    width: f32,
    value: &mut T,
    title: &str,
    choices: &[(T, &str)],
) {
    tile(ui, width, |ui| {
        ui.label(RichText::new(title).color(tokens().text));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (choice, label) in choices {
                if ui
                    .add(Button::new(*label).small().selected(*value == *choice))
                    .clicked()
                {
                    *value = *choice;
                }
            }
        });
    });
}

/// The title of a group of settings.
fn group(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(theme::pixel_text(title, 15.0).color(tokens().muted));
    ui.add_space(2.0);
}

fn settings(app: &mut App, ui: &mut Ui) {
    use crate::config::{AfterLaunch, Language};
    let t = app.t;
    let ctx = ui.ctx().clone();
    header(ui, t.nav_settings, None, |_| {});
    let before = app.config.settings.clone();
    let s = &mut app.config.settings;
    let gap = 16.0;
    let total = ui.available_width().min(920.0);
    let half = (total - gap) / 2.0;
    let row = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            add(ui);
        });
        ui.add_space(4.0);
    };

    group(ui, t.group_general);
    row(ui, &mut |ui| {
        choice_tile(
            ui,
            half,
            &mut s.language,
            t.language,
            &[
                (None, t.language_system),
                (Some(Language::English), "English"),
                (Some(Language::French), "Français"),
            ],
        );
        choice_tile(
            ui,
            half,
            &mut s.after_launch,
            t.after_launch,
            &[
                (AfterLaunch::KeepOpen, t.keep_open),
                (AfterLaunch::Minimize, t.minimize),
                (AfterLaunch::Close, t.close),
            ],
        );
    });
    row(ui, &mut |ui| {
        lever_tile(
            ui,
            half,
            &mut s.evening_veil,
            t.evening_veil,
            Some(t.evening_veil_hint),
        );
        lever_tile(
            ui,
            half,
            &mut s.share_settings,
            t.share_settings,
            Some(t.share_settings_hint),
        );
    });

    group(ui, t.group_updates);
    row(ui, &mut |ui| {
        lever_tile(ui, half, &mut s.check_updates, t.check_updates, None);
        lever_tile(
            ui,
            half,
            &mut s.prefetch_nightly,
            t.prefetch_nightly,
            Some(t.prefetch_nightly_hint),
        );
    });
    row(ui, &mut |ui| {
        lever_tile(ui, half, &mut s.prune_unused, t.prune_unused, None);
    });

    group(ui, t.group_folders);
    ui.horizontal_wrapped(|ui| {
        if ui.add(Button::new(t.open_launcher_folder)).clicked() {
            let _ = std::fs::create_dir_all(&app.layout.home);
            let _ = open::that(&app.layout.home);
        }
        if ui.add(Button::new(t.open_logs)).clicked() {
            let _ = std::fs::create_dir_all(app.layout.logs());
            let _ = open::that(app.layout.logs());
        }
        if ui.add(Button::new(t.open_backups)).clicked() {
            let _ = std::fs::create_dir_all(app.layout.backups());
            let _ = open::that(app.layout.backups());
        }
    });
    ui.label(theme::faint(app.layout.home.display().to_string()));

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_of_cards_never_spills_out_of_its_width() {
        for width in [200.0, 640.0, 960.0, 1064.0, 1800.0] {
            let (columns, card) = grid_columns(width, 230.0, 16.0);
            assert!(columns >= 1);
            let used = columns as f32 * card + (columns as f32 - 1.0) * 16.0;
            assert!(used <= width + 0.5, "{width}: {used}");
            // A card is never narrower than asked, unless one alone does not fit
            assert!(card >= 230.0 || columns == 1);
        }
    }
}
