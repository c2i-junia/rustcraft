//! The Play tab: a picture of the game over the whole page with what the version brings, and a
//! bar across the bottom: the installation to play at the left, the big button in the middle
//! (or the download under way), the player at the right.

use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, RichText, Sense, Ui, UiBuilder};

use super::{
    assets::{self, Picture},
    shell::GUTTER,
    theme::{self, c},
    widgets::{self, Button, Tone},
    App,
};
use crate::{
    config::{Installation, Track},
    i18n::fill,
    install::Stage,
};

/// The height of the bar at the bottom.
const BAR: f32 = 88.0;
/// The size of the big button.
const PLAY: egui::Vec2 = vec2(250.0, 60.0);

/// The picture behind an installation's Play tab.
pub fn picture_of(installation: &Installation) -> Picture {
    match installation.track {
        Track::Stable => Picture::Terrain,
        Track::Nightly => Picture::Abyss,
        Track::Official => Picture::Multiplayer,
        Track::Fixed(_) => Picture::Caves,
    }
}

/// What the big button does for an installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    /// Its version is not on disk, and none it ran before is.
    Install,
    /// A newer version than the one it ran last is to download.
    Update,
    Playing,
    Downloading,
}

/// What the big button of `installation` does, given the version it runs now, whether that
/// version is installed, downloading, and whether its game runs.
pub fn action(
    installation: &Installation,
    version: Option<&str>,
    installed: &[String],
    downloading: bool,
    running: bool,
) -> Action {
    if running {
        return Action::Playing;
    }
    if downloading {
        return Action::Downloading;
    }
    match version {
        Some(v) if !installed.iter().any(|i| i == v) => {
            let ran_before = installation
                .last_version
                .as_ref()
                .is_some_and(|last| last != v && installed.contains(last));
            if ran_before {
                Action::Update
            } else {
                Action::Install
            }
        }
        _ => Action::Play,
    }
}

pub fn tab(app: &mut App, ui: &mut Ui, rect: Rect) {
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - BAR), rect.max);
    let hero = Rect::from_min_max(rect.min, pos2(rect.right(), bar.top()));
    let id = app.selected();
    let Some(installation) = app.config.get(&id).cloned() else {
        return;
    };
    assets::cover(ui, picture_of(&installation), hero);
    gradient(
        ui.painter(),
        hero,
        c::BG,
        &[
            (0.0, 0.25),
            (0.25, 0.0),
            (0.45, 0.0),
            (0.8, 0.8),
            (1.0, 1.0),
        ],
    );
    // A veil from the left, for the text over the picture to read
    let mut mesh = egui::Mesh::default();
    let veil = Rect::from_min_max(
        hero.min,
        pos2(hero.left() + hero.width() * 0.7, hero.bottom()),
    );
    for (x, opacity) in [(veil.left(), 0.7), (veil.right(), 0.0)] {
        let color = theme::alpha(c::BG, opacity);
        mesh.colored_vertex(pos2(x, veil.top()), color);
        mesh.colored_vertex(pos2(x, veil.bottom()), color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
    let teaser = Rect::from_min_max(
        pos2(hero.left() + GUTTER + 8.0, hero.top() + 24.0),
        pos2(
            (hero.left() + GUTTER + 560.0).min(hero.right() - GUTTER),
            hero.bottom() - 20.0,
        ),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(teaser)
            .layout(egui::Layout::bottom_up(egui::Align::Min)),
        |ui| teaser_text(app, ui, &installation),
    );

    let painter = ui.painter();
    painter.rect_filled(bar, 0.0, c::SIDE);
    painter.rect_filled(
        Rect::from_min_size(bar.min, vec2(bar.width(), 1.0)),
        0.0,
        c::LINE_SOFT,
    );
    // The middle holds the big button, or the download that stands for it; the sides share
    // what is left
    let middle = vec2(PLAY.x + 90.0, PLAY.y);
    let side = ((bar.width() - middle.x) / 2.0 - GUTTER - 20.0).max(120.0);
    let selector = Rect::from_min_size(
        pos2(bar.left() + GUTTER, bar.center().y - 26.0),
        vec2(side.min(300.0), 52.0),
    );
    installation_selector(app, ui, selector, &installation);
    match app.version_of(&id).filter(|v| app.download_of(v).is_some()) {
        Some(version) => download_bar(
            app,
            ui,
            Rect::from_center_size(bar.center(), middle),
            &version,
        ),
        None => play_button(
            app,
            ui,
            Rect::from_center_size(bar.center(), PLAY),
            &installation,
        ),
    }
    player(app, ui, bar);
}

/// A vertical gradient of `color` over `rect`: each stop is a height (0 to 1) and an opacity.
pub fn gradient(painter: &egui::Painter, rect: Rect, color: Color32, stops: &[(f32, f32)]) {
    let mut mesh = egui::Mesh::default();
    for (n, (at, opacity)) in stops.iter().enumerate() {
        let y = rect.top() + rect.height() * at;
        let color = theme::alpha(color, *opacity);
        mesh.colored_vertex(Pos2::new(rect.left(), y), color);
        mesh.colored_vertex(Pos2::new(rect.right(), y), color);
        if n > 0 {
            let i = (n as u32) * 2;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The first sentence of a point of the notes: what it is about.
pub fn headline(item: &str) -> &str {
    let line = item.lines().next().unwrap_or_default();
    match line.find(". ") {
        Some(end) => &line[..=end],
        None => line,
    }
}

/// Over the picture, from the bottom up: a link to the notes, the first points of the notes of
/// the version the installation runs, the version and its channel.
fn teaser_text(app: &mut App, ui: &mut Ui, installation: &Installation) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    let version = app.version_of(&installation.id);
    let build = version.as_deref().and_then(|v| app.build(v));
    ui.spacing_mut().item_spacing.y = 6.0;
    let items: Vec<String> = build
        .as_ref()
        .and_then(|b| match app.notes_of(&ctx, b) {
            Some(Ok(notes)) => Some(
                notes
                    .sections
                    .iter()
                    .flat_map(|s| &s.areas)
                    .flat_map(|a| &a.items)
                    .take(2)
                    .map(|item| headline(item).to_string())
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default();
    if let Some(build) = build.as_ref().filter(|b| b.notes_url.is_some()) {
        ui.add_space(4.0);
        if ui.add(Button::new(t.read_patch_notes).small()).clicked() {
            app.open_notes(&build.version);
        }
    }
    for item in items.iter().rev() {
        ui.add(
            egui::Label::new(RichText::new(item).color(c::FG).size(15.0))
                .wrap()
                .halign(egui::Align::Min),
        );
    }
    if version.is_none() {
        let why = if app.index_loading() {
            t.reading_index
        } else {
            t.no_version_for_installation
        };
        ui.label(RichText::new(why).color(c::FG_2));
    }
    ui.add_space(2.0);
    let title = version.clone().unwrap_or_else(|| installation.name.clone());
    ui.add(
        egui::Label::new(
            RichText::new(title)
                .font(theme::display_font(32.0))
                .color(c::FG_STRONG),
        )
        .wrap(),
    );
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (label, tone) = if installation.is_nightly() {
            (t.channel_nightly, Tone::Mode)
        } else {
            (t.channel_stable, Tone::Ok)
        };
        widgets::pill(ui, label, tone);
        if let Some(build) = &build {
            ui.label(RichText::new(build.day()).color(c::FG_2).size(13.0));
        }
    });
}

/// The installation that the big button plays: its icon, name and version; a click opens the
/// list of the installations to choose another.
fn installation_selector(app: &mut App, ui: &mut Ui, rect: Rect, installation: &Installation) {
    let t = app.t;
    let response = ui.interact(
        rect,
        egui::Id::unique("installation-selector"),
        Sense::click(),
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &installation.name));
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        0.0,
        if response.hovered() {
            c::SURFACE_HOVER
        } else {
            c::BG
        },
    );
    painter.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(
            2.0,
            if response.hovered() {
                c::LINE_STRONG
            } else {
                c::LINE
            },
        ),
        egui::StrokeKind::Inside,
    );
    let icon = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(36.0, 36.0));
    widgets::slot(painter, icon, installation.icon());
    let text = Rect::from_min_max(
        pos2(icon.right() + 10.0, rect.top()),
        pos2(rect.right() - 28.0, rect.bottom()),
    );
    let clipped = painter.with_clip_rect(text);
    clipped.text(
        pos2(text.left(), rect.top() + 9.0),
        Align2::LEFT_TOP,
        &installation.name,
        theme::medium_font(14.0),
        c::FG_STRONG,
    );
    let version = app
        .version_of(&installation.id)
        .unwrap_or_else(|| "…".into());
    clipped.text(
        pos2(text.left(), rect.top() + 28.0),
        Align2::LEFT_TOP,
        version,
        theme::body_font(12.5),
        c::MUTED,
    );
    painter.text(
        pos2(rect.right() - 16.0, rect.center().y),
        Align2::CENTER_CENTER,
        "▴",
        theme::body_font(14.0),
        c::FG_2,
    );
    let mut chosen = None;
    egui::Popup::menu(&response)
        .align(egui::RectAlign::TOP_START)
        .width(rect.width().max(300.0))
        .frame(widgets::menu_frame())
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for other in app.config.installations.clone() {
                if selector_row(app, ui, &other, other.id == installation.id).clicked() {
                    chosen = Some(other.id.clone());
                }
            }
            ui.add_space(2.0);
            if widgets::menu_item(ui, t.manage_installations, false).clicked() {
                chosen = Some(String::new());
            }
        });
    match chosen.as_deref() {
        Some("") => app.tab = super::Tab::Installations,
        Some(id) => {
            app.config.selected = Some(id.to_string());
            app.save();
        }
        None => {}
    }
}

fn selector_row(
    app: &App,
    ui: &mut Ui,
    installation: &Installation,
    chosen: bool,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::MenuItem, true, chosen, &installation.name)
    });
    let painter = ui.painter();
    if response.hovered() || chosen {
        painter.rect_filled(rect, 0.0, c::SURFACE_2_HOVER);
    }
    let icon = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(32.0, 32.0));
    widgets::slot(painter, icon, installation.icon());
    let clip = Rect::from_min_max(pos2(icon.right() + 10.0, rect.top()), rect.max);
    let clipped = painter.with_clip_rect(clip);
    clipped.text(
        pos2(clip.left(), rect.top() + 6.0),
        Align2::LEFT_TOP,
        &installation.name,
        theme::medium_font(14.0),
        c::FG_STRONG,
    );
    clipped.text(
        pos2(clip.left(), rect.top() + 24.0),
        Align2::LEFT_TOP,
        app.version_of(&installation.id)
            .unwrap_or_else(|| "…".into()),
        theme::body_font(12.0),
        c::MUTED,
    );
    response
}

/// The big button: play, install, update, or the game under way.
fn play_button(app: &mut App, ui: &mut Ui, rect: Rect, installation: &Installation) {
    let t = app.t;
    let version = app.version_of(&installation.id);
    let action = action(
        installation,
        version.as_deref(),
        &app.installed,
        false,
        app.game_of(&installation.id).is_some(),
    );
    let label = match action {
        Action::Play | Action::Downloading => t.play,
        Action::Install => t.install,
        Action::Update => t.update,
        Action::Playing => t.playing,
    };
    let under = matches!(action, Action::Install | Action::Update)
        .then(|| {
            version
                .as_deref()
                .and_then(|v| app.build(v))
                .and_then(|b| b.file().map(|f| f.size))
                .map(|size| fill(t.size_to_download, &[&theme::size(size, app.french())]))
        })
        .flatten();
    let enabled = action != Action::Playing;
    let response = ui.interact(
        rect,
        egui::Id::unique("play-button"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let painter = ui.painter();
    let pressed = enabled && response.is_pointer_button_down_on();
    let ink = if enabled { c::ACCENT_FG } else { c::MUTED };
    if enabled {
        widgets::bevel(
            painter,
            rect,
            if response.hovered() {
                c::ACCENT_HOVER
            } else {
                c::ACCENT
            },
            c::ACCENT_EDGE,
            Some(c::ACCENT_HI),
            Some(c::ACCENT_EDGE),
            pressed,
        );
    } else {
        widgets::bevel(painter, rect, c::SURFACE_2, c::LINE, None, None, false);
    }
    let shift = if pressed { 1.0 } else { 0.0 };
    let lift = if under.is_some() { 8.0 } else { 0.0 };
    painter.text(
        pos2(rect.center().x, rect.center().y - lift + shift - 1.0),
        Align2::CENTER_CENTER,
        label,
        theme::display_font(26.0),
        ink,
    );
    if let Some(under) = under {
        painter.text(
            pos2(rect.center().x, rect.center().y + 16.0 + shift),
            Align2::CENTER_CENTER,
            under,
            theme::medium_font(12.0),
            theme::alpha(ink, 0.8),
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            0.0,
            egui::Stroke::new(2.0, c::FOCUS),
            egui::StrokeKind::Outside,
        );
    }
    if response.clicked() {
        let ctx = ui.ctx().clone();
        app.play(&ctx, &installation.id);
    }
}

/// In place of the big button while its version downloads: how far, and a cancel.
fn download_bar(app: &mut App, ui: &mut Ui, rect: Rect, version: &str) {
    let t = app.t;
    let Some(download) = app.download_of(version) else {
        return;
    };
    let load = |n: &std::sync::atomic::AtomicU64| n.load(std::sync::atomic::Ordering::Relaxed);
    let (done, total) = (
        load(&download.progress.done),
        load(&download.progress.total),
    );
    let fraction = download.progress.fraction();
    let french = app.french();
    let line = match download.progress.stage() {
        Stage::Verifying => t.stage_verify.to_string(),
        Stage::Unpacking => t.stage_unpack.to_string(),
        _ => fill(
            t.downloading_progress,
            &[
                &format!("{:.0}", fraction * 100.0),
                &theme::size(done, french),
                &theme::size(total.max(done), french),
            ],
        ),
    };
    let cancel_width = 84.0;
    let column = Rect::from_min_max(
        rect.min,
        pos2(rect.right() - cancel_width - 12.0, rect.max.y),
    );
    let painter = ui.painter();
    painter.with_clip_rect(column).text(
        pos2(column.left(), column.top() + 8.0),
        Align2::LEFT_TOP,
        line,
        theme::medium_font(13.0),
        c::FG,
    );
    widgets::progress(
        painter,
        Rect::from_min_max(
            pos2(column.left(), column.bottom() - 22.0),
            pos2(column.right(), column.bottom() - 8.0),
        ),
        fraction,
    );
    let cancel = Rect::from_min_size(
        pos2(rect.right() - cancel_width, rect.center().y - 18.0),
        vec2(cancel_width, 36.0),
    );
    let clicked = ui
        .put(
            cancel,
            Button::new(t.cancel)
                .min_size(cancel.size())
                .hint(t.resumes_later),
        )
        .clicked();
    if clicked {
        app.cancel_download(version);
    }
}

/// The player, at the right of the bar.
fn player(app: &App, ui: &mut Ui, bar: Rect) {
    let t = app.t;
    let right = bar.right() - GUTTER;
    let width = ((bar.width() - PLAY.x - 90.0) / 2.0 - GUTTER - 20.0).max(0.0);
    let clip = Rect::from_min_max(pos2(right - width, bar.top()), pos2(right, bar.bottom()));
    let painter = ui.painter().with_clip_rect(clip);
    painter.text(
        pos2(right, bar.center().y - 10.0),
        Align2::RIGHT_CENTER,
        t.player,
        theme::body_font(12.0),
        c::FAINT,
    );
    let (name, color) = match app.friends.player() {
        Some(name) => (name.to_string(), c::FG_STRONG),
        None => (t.not_signed_in.to_string(), c::FG_2),
    };
    painter.text(
        pos2(right, bar.center().y + 9.0),
        Align2::RIGHT_CENTER,
        name,
        theme::medium_font(15.0),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn the_big_button_installs_updates_or_plays_as_the_disk_says() {
        let config = Config::default();
        let mut nightly = config.get("nightly").unwrap().clone();
        let (old, new) = (
            "0.27.0-nightly.1".to_string(),
            "0.27.0-nightly.2".to_string(),
        );
        // Nothing on disk: install
        assert_eq!(
            action(&nightly, Some(&new), &[], false, false),
            Action::Install
        );
        // What it ran before is there, a newer build is out: update
        nightly.last_version = Some(old.clone());
        assert_eq!(
            action(
                &nightly,
                Some(&new),
                std::slice::from_ref(&old),
                false,
                false
            ),
            Action::Update
        );
        // The newer build is there: play
        assert_eq!(
            action(
                &nightly,
                Some(&new),
                &[old.clone(), new.clone()],
                false,
                false
            ),
            Action::Play
        );
        // A game under way, or a download, wins over the rest
        assert_eq!(
            action(&nightly, Some(&new), &[], false, true),
            Action::Playing
        );
        assert_eq!(
            action(&nightly, Some(&new), &[], true, false),
            Action::Downloading
        );
        // Without any version (no index yet), Play explains why when clicked
        assert_eq!(action(&nightly, None, &[], false, false), Action::Play);
    }
}
