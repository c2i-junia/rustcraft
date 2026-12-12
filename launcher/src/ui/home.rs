//! The frame of the window and the home screen. The picture of the chosen installation fills the
//! window; the bar at the top holds the logo and the state of things (the official server, the
//! games under way, the downloads, the launcher's own update); the hotbar at the bottom chooses
//! the screen, keys 1 to 5 as in the game. Home shows what the build brings, the installations as
//! cards and the big button.

use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Key, Layout, Pos2, Rect, Sense, Ui, UiBuilder,
};

use super::{
    assets, screens,
    theme::{self, tokens},
    widgets::{self, Button, Icon, Surface},
    App, Screen,
};
use crate::{
    config::{Installation, Track},
    friends::{Friend, Friends},
    i18n::{self, fill},
    index::Build,
    install::Stage,
    selfupdate,
};

/// The height of the bar at the top.
const TOP: f32 = 56.0;
/// The height kept for the hotbar at the bottom.
const BOTTOM: f32 = 92.0;
/// The size of an installation's card on the home screen.
const CARD: egui::Vec2 = vec2(150.0, 86.0);
/// How much the chosen card rises.
const LIFT: f32 = 10.0;
/// The width of the big button, and of what stands over it.
const PLAY_WIDTH: f32 = 270.0;

/// The screens of the hotbar, in the order of their keys.
const SCREENS: [Screen; 5] = [
    Screen::Play,
    Screen::Installations,
    Screen::Versions,
    Screen::News,
    Screen::Settings,
];
const KEYS: [Key; 5] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5];

fn slot_of(app: &App, screen: Screen) -> (&'static Icon, &'static str) {
    let t = app.t;
    match screen {
        Screen::Play => (&widgets::ICON_PLAY, t.nav_play),
        Screen::Installations => (&widgets::ICON_CHEST, t.nav_installations),
        Screen::Versions => (&widgets::ICON_LAYERS, t.nav_versions),
        Screen::News => (&widgets::ICON_BOOK, t.nav_news),
        Screen::Settings => (&widgets::ICON_GEAR, t.nav_settings),
    }
}

/// The whole window, but the dialogs and the toast.
pub fn window(app: &mut App, ui: &mut Ui) {
    keys(app, ui.ctx());
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(theme::night()))
        .show(ui, |ui| {
            let full = ui.max_rect();
            backdrop(app, ui, full);
            let view = Rect::from_min_max(
                pos2(full.left(), full.top() + TOP),
                pos2(full.right(), full.bottom() - BOTTOM),
            );
            match app.screen {
                Screen::Play => play(app, ui, view),
                screen => {
                    let inner = view.shrink2(vec2(28.0, 8.0));
                    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                        ui.set_clip_rect(inner);
                        screens::show(app, ui, screen);
                    });
                }
            }
            top_bar(
                app,
                ui,
                Rect::from_min_size(full.min, vec2(full.width(), TOP)),
            );
            hotbar(app, ui, full);
            corner_chunk(app, ui, full);
            ui.painter().text(
                full.right_bottom() - vec2(14.0, 8.0),
                Align2::RIGHT_BOTTOM,
                format!("{} {}", app.t.launcher, selfupdate::VERSION),
                FontId::proportional(12.0),
                tokens().muted,
            );
        });
}

/// Keys 1 to 5 choose a screen, unless a window or a text field has the keyboard.
fn keys(app: &mut App, ctx: &egui::Context) {
    if app.dialog.is_some() || ctx.egui_wants_keyboard_input() {
        return;
    }
    let pressed = ctx.input(|i| KEYS.iter().position(|key| i.key_pressed(*key)));
    if let Some(n) = pressed {
        app.screen = SCREENS[n];
    }
}

/// The picture of the chosen installation, darkened so that text reads over it.
fn backdrop(app: &App, ui: &Ui, rect: Rect) {
    let image = app
        .config
        .get(&app.selected())
        .map(|i| i.image)
        .unwrap_or_default();
    screens::cover(ui, image, rect, 0);
    let night = theme::night();
    if app.screen == Screen::Play {
        gradient(
            ui.painter(),
            rect,
            night,
            &[(0.0, 0.6), (0.2, 0.0), (0.45, 0.0), (0.8, 0.9), (1.0, 1.0)],
        );
    } else {
        ui.painter()
            .rect_filled(rect, 0.0, theme::alpha(tokens().panel, 0.9));
    }
    if app.config.settings.evening_veil {
        let veil = local_hour().map(veil).unwrap_or(0.0);
        if veil > 0.0 {
            ui.painter()
                .rect_filled(rect, 0.0, theme::alpha(night, veil));
        }
    }
}

/// A vertical gradient of `color` over `rect`: each stop is a height (0 to 1) and an opacity.
pub(super) fn gradient(painter: &egui::Painter, rect: Rect, color: Color32, stops: &[(f32, f32)]) {
    let mut mesh = egui::Mesh::default();
    for (n, (at, opacity)) in stops.iter().enumerate() {
        let y = rect.top() + rect.height() * at;
        let c = theme::alpha(color, *opacity);
        mesh.colored_vertex(Pos2::new(rect.left(), y), c);
        mesh.colored_vertex(Pos2::new(rect.right(), y), c);
        if n > 0 {
            let i = (n as u32) * 2;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The local hour, with its minutes as a fraction; `None` where it cannot be read.
fn local_hour() -> Option<f32> {
    #[cfg(unix)]
    {
        // SAFETY: `time` and `localtime_r` write only into the values handed to them.
        unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&now, &mut tm).is_null() {
                return None;
            }
            Some(tm.tm_hour as f32 + tm.tm_min as f32 / 60.0)
        }
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// How dark the evening veil is at `hour`: nothing by day, falling with the dusk from 18 h,
/// darkest at night, lifting with the dawn until 8 h.
fn veil(hour: f32) -> f32 {
    const NIGHT: f32 = 0.45;
    let share = match hour {
        h if h < 5.0 => 1.0,
        h if h < 8.0 => (8.0 - h) / 3.0,
        h if h < 18.0 => 0.0,
        h if h < 21.0 => (h - 18.0) / 3.0,
        _ => 1.0,
    };
    share * NIGHT
}

/// A small bevelled label of the bar at the top, with a coloured square before its text.
fn chip(ui: &mut Ui, dot: Option<Color32>, text: &str) -> egui::Response {
    let k = tokens();
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(13.5), k.text);
    let lead = if dot.is_some() { 16.0 } else { 0.0 };
    let size = vec2(galley.size().x + 24.0 + lead, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    widgets::raised(
        painter,
        rect,
        if response.hovered() {
            k.raise_hover
        } else {
            k.raise
        },
    );
    if let Some(dot) = dot {
        let square =
            Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(8.0, 8.0));
        painter.rect_filled(square.expand(2.0), 0.0, theme::alpha(dot, 0.25));
        painter.rect_filled(square, 0.0, dot);
    }
    painter.galley(
        pos2(
            rect.left() + 12.0 + lead,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        k.text,
    );
    response
}

fn top_bar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = app.t;
    let k = tokens();
    let inner = rect.shrink2(vec2(20.0, 0.0));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.add(
                egui::Image::from_bytes("bytes://title.png", assets::TITLE)
                    .fit_to_exact_size(vec2(190.0, 31.0))
                    .texture_options(egui::TextureOptions::NEAREST),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                // No account is known to the launcher: nothing stands for it yet
                official_chip(app, ui);
                for game in &app.games {
                    let name = app
                        .config
                        .get(&game.installation)
                        .map(|i| i.name.clone())
                        .unwrap_or_default();
                    chip(ui, Some(k.ok), &fill(t.in_game, &[&name]));
                }
                // The download home shows and the one in the corner have their own chunk
                let shown = [shown_download(app), corner_download(app)];
                let mut open_home = None;
                for download in &app.downloads {
                    if shown.contains(&Some(download.version.clone())) {
                        continue;
                    }
                    let percent = format!("{:.0}", download.progress.fraction() * 100.0);
                    let response = chip(
                        ui,
                        Some(k.experience),
                        &fill(t.downloads_under_way, &[&download.version, &percent]),
                    );
                    if response.clicked() {
                        open_home = download.installation.clone();
                    }
                }
                if let Some(id) = open_home {
                    app.config.selected = Some(id);
                    app.screen = Screen::Play;
                }
                launcher_update(app, ui);
                if app.index_offline || (app.index.is_none() && app.index_error.is_some()) {
                    chip(ui, Some(k.danger), t.offline);
                }
            });
        },
    );
}

/// The launcher's own update: offered, under way, or waiting for a restart.
fn launcher_update(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    if app.updated {
        if ui
            .add(Button::accent(t.restart_to_update).small())
            .clicked()
        {
            let _ = selfupdate::restart();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    } else if let Some((progress, _)) = &app.update {
        widgets::gauge(ui, progress.fraction(), vec2(120.0, 12.0));
    } else if let Some(entry) = app
        .index
        .as_ref()
        .filter(|_| app.config.settings.check_updates)
        .and_then(selfupdate::newer)
    {
        let label = fill(t.launcher_update, &[&entry.version]);
        if ui.add(Button::accent(label).small()).clicked() {
            app.start_update(&ctx);
        }
    }
}

/// The state of the official server. A click chooses its installation, or adds it.
fn official_chip(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    let k = tokens();
    let (dot, text) = match &app.official {
        Some(o) if o.network.lobby == "open" => (
            k.ok,
            fill(t.official_chip_players, &[&o.network.players.to_string()]),
        ),
        Some(o) if o.network.lobby == "starting" => (k.accent, t.official_chip_starting.into()),
        Some(_) => (k.muted, t.official_chip_asleep.into()),
        None if app.official_error => (k.danger, t.official_chip_offline.into()),
        // Not read yet
        None => return,
    };
    let official = app
        .config
        .installations
        .iter()
        .find(|i| i.track == Track::Official)
        .map(|i| i.id.clone());
    let mut hint = Vec::new();
    if let Some(o) = &app.official {
        if let Some(commit) = o.version.as_ref().and_then(|v| v.commit.as_deref()) {
            hint.push(fill(t.official_runs, &[&commit[..commit.len().min(9)]]));
        }
        hint.push(fill(
            t.players_games,
            &[&o.network.players.to_string(), &o.network.games.to_string()],
        ));
    }
    hint.push(screens::official_build_line(app));
    hint.push(
        if official.is_some() {
            t.official_chip_join
        } else {
            t.official_chip_add
        }
        .into(),
    );
    let response = chip(ui, Some(dot), &text).on_hover_text(hint.join("\n"));
    if response.clicked() {
        let id = match official {
            Some(id) => id,
            None => match app.add_official_installation() {
                Some(id) => id,
                None => return,
            },
        };
        app.config.selected = Some(id);
        app.screen = Screen::Play;
        app.save();
        app.refresh_official(ui.ctx());
    }
}

/// The hotbar: a slot per screen, its key in the corner and its name under its icon.
fn hotbar(app: &mut App, ui: &mut Ui, full: Rect) {
    let k = tokens();
    let slot = vec2(100.0, 62.0);
    let (gap, pad) = (3.0, 3.0);
    let n = SCREENS.len() as f32;
    let size = vec2(n * slot.x + (n - 1.0) * gap + 2.0 * pad, slot.y + 2.0 * pad);
    let rect = Rect::from_center_size(
        pos2(full.center().x, full.bottom() - 14.0 - size.y / 2.0),
        size,
    );
    let painter = ui.painter();
    painter.rect_filled(rect.expand(k.bevel_width), 0.0, k.bevel_hi);
    painter.rect_filled(rect, 0.0, theme::alpha(k.bevel_lo, 0.9));
    for (n, screen) in SCREENS.into_iter().enumerate() {
        let (icon, label) = slot_of(app, screen);
        let at = Rect::from_min_size(rect.min + vec2(pad + n as f32 * (slot.x + gap), pad), slot);
        let key = (n + 1).to_string();
        let chosen = app.screen == screen;
        let response = ui.put(at, |ui: &mut Ui| {
            widgets::slot(ui, slot, icon, &key, label, chosen)
        });
        if response.clicked() {
            app.screen = screen;
        }
    }
}

/// The download the corner shows, as a small chunk: the first one home does not show.
fn corner_download(app: &App) -> Option<String> {
    let shown = shown_download(app);
    app.downloads
        .iter()
        .map(|d| d.version.clone())
        .find(|v| Some(v) != shown.as_ref())
}

/// The numbers of a download under way: how far it is, its bytes, its speed and its stage.
pub(super) struct Under {
    pub(super) fraction: f32,
    pub(super) done: u64,
    pub(super) total: u64,
    pub(super) speed: f64,
    pub(super) stage: Stage,
    pub(super) installation: Option<String>,
}

pub(super) fn under_way(app: &App, version: &str) -> Option<Under> {
    let download = app.download_of(version)?;
    let load = |n: &std::sync::atomic::AtomicU64| n.load(std::sync::atomic::Ordering::Relaxed);
    Some(Under {
        fraction: download.progress.fraction(),
        done: load(&download.progress.done),
        total: load(&download.progress.total),
        speed: download.speed(),
        stage: download.progress.stage(),
        installation: download.installation.clone(),
    })
}

impl Under {
    /// The blocks laid: all of them once the archive is in and is checked or unpacked.
    pub(super) fn laid(&self) -> usize {
        match self.stage {
            Stage::Verifying | Stage::Unpacking => usize::MAX,
            _ => blocks_laid(self.fraction),
        }
    }
}

/// A download under way while home does not show it: a small chunk at the bottom left, beside
/// the hotbar. A click opens home on its installation; the cross cancels it.
fn corner_chunk(app: &mut App, ui: &mut Ui, full: Rect) {
    let Some(version) = corner_download(app) else {
        return;
    };
    let Some(under) = under_way(app, &version) else {
        return;
    };
    let k = tokens();
    let french = app.french();
    let size = vec2(184.0, 56.0);
    let rect = Rect::from_min_size(
        pos2(full.left() + 14.0, full.bottom() - 14.0 - size.y),
        size,
    );
    let response = ui.interact(rect, egui::Id::unique("corner-download"), Sense::click());
    let painter = ui.painter();
    painter.add(widgets::surface_shape(rect, Surface::Glass));
    let chunk = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(80.0, 40.0));
    paint_chunk(painter, chunk, under.laid());
    let text_left = chunk.right() + 10.0;
    painter.text(
        pos2(text_left, rect.top() + 9.0),
        Align2::LEFT_TOP,
        format!("{:.0} %", under.fraction * 100.0),
        theme::pixel_font(16.0),
        k.accent_hi,
    );
    painter.text(
        pos2(text_left, rect.bottom() - 9.0),
        Align2::LEFT_BOTTOM,
        format!("{}/s", theme::size(under.speed as u64, french)),
        FontId::proportional(12.0),
        k.muted,
    );
    let cross = Rect::from_min_size(
        pos2(rect.right() - 28.0, rect.top() + 6.0),
        vec2(22.0, 22.0),
    );
    let cancel = ui
        .put(cross, Button::new("×").small().min_size(vec2(22.0, 22.0)))
        .on_hover_text(app.t.cancel)
        .clicked();
    if cancel {
        app.cancel_download(&version);
    } else if response
        .on_hover_text(fill(app.t.installing_version, &[&version]))
        .clicked()
    {
        if let Some(id) = under.installation {
            app.config.selected = Some(id);
        }
        app.screen = Screen::Play;
    }
}

/// The version of the chosen installation that home shows the download of.
fn shown_download(app: &App) -> Option<String> {
    if app.screen != Screen::Play {
        return None;
    }
    app.version_of(&app.selected())
        .filter(|v| app.download_of(v).is_some())
}

fn play(app: &mut App, ui: &mut Ui, view: Rect) {
    let id = app.selected();
    let Some(installation) = app.config.get(&id).cloned() else {
        return;
    };
    let version = app.version_of(&id);
    let build = version.as_deref().and_then(|v| app.build(v));
    let margin = 28.0;
    let dock = Rect::from_min_max(
        pos2(view.left() + margin, view.bottom() - CARD.y - 4.0),
        pos2(view.right() - margin, view.bottom() - 4.0),
    );
    let right = view.right() - margin;
    let mut column_bottom = dock.top() - 18.0;

    if let Some(v) = shown_download(app) {
        let height = download_card(app, ui, &v, pos2(right, column_bottom));
        column_bottom -= height + 14.0;
    }
    friends_panel(
        app,
        ui,
        Rect::from_min_max(
            pos2(right - 260.0, view.top() + 30.0),
            pos2(right, column_bottom),
        ),
    );
    let news = Rect::from_min_max(
        pos2(view.left() + margin, view.top() + 30.0),
        pos2(
            (view.left() + margin + 440.0).min(right - PLAY_WIDTH - 24.0),
            dock.top() - LIFT - 18.0,
        ),
    );
    ui.scope_builder(UiBuilder::new().max_rect(news), |ui| {
        ui.set_clip_rect(news.expand(6.0));
        whats_new(app, ui, &installation, version.as_deref(), build.as_ref());
    });
    dock_row(app, ui, dock, &id, version.as_deref());
}

/// Text with the game's hard shadow under it, wrapped at `width`.
fn shadowed(ui: &mut Ui, text: &str, font: FontId, color: Color32, width: f32, offset: f32) {
    shadowed_rows(ui, text, font, color, width, offset, usize::MAX);
}

/// The same, cut after `rows` lines with an ellipsis.
fn shadowed_rows(
    ui: &mut Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    offset: f32,
    rows: usize,
) {
    let job = |color: Color32| {
        let mut job = egui::text::LayoutJob::simple(text.to_string(), font.clone(), color, width);
        job.wrap.max_rows = rows;
        job
    };
    let galley = ui.painter().layout_job(job(color));
    let shadow = ui.painter().layout_job(job(Color32::BLACK));
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter()
        .galley(rect.min + vec2(offset, offset), shadow, Color32::BLACK);
    ui.painter().galley(rect.min, galley, color);
}

/// The first sentence of a point of the notes: what it is about.
fn headline(item: &str) -> &str {
    let line = item.lines().next().unwrap_or_default();
    match line.find(". ") {
        Some(end) => &line[..=end],
        None => line,
    }
}

/// The version the installation runs, its day, and the first points of its notes.
fn whats_new(
    app: &mut App,
    ui: &mut Ui,
    installation: &Installation,
    version: Option<&str>,
    build: Option<&Build>,
) {
    let t = app.t;
    let k = tokens();
    let ctx = ui.ctx().clone();
    let width = ui.available_width();
    let title = version.unwrap_or(&installation.name);
    let mut size = 44.0;
    while size > 22.0
        && ui
            .painter()
            .layout_no_wrap(title.to_string(), theme::pixel_font(size), k.text)
            .size()
            .x
            > width
    {
        size -= 4.0;
    }
    shadowed(ui, title, theme::pixel_font(size), k.text, width, 3.0);
    ui.add_space(2.0);
    let mut line = vec![screens::track_label(app, &installation.track)];
    if let Some(build) = build {
        line.push(build.day());
    }
    line.push(
        installation
            .last_played
            .map(|at| fill(t.last_played, &[&i18n::ago(t, at)]))
            .unwrap_or_else(|| t.never_played.into()),
    );
    let soft = theme::mix(k.text, k.muted, 0.3);
    shadowed(
        ui,
        &line.join(" · "),
        FontId::proportional(15.0),
        soft,
        width,
        1.0,
    );
    if installation.track == Track::Official {
        shadowed(
            ui,
            &screens::official_build_line(app),
            FontId::proportional(13.5),
            k.muted,
            width,
            1.0,
        );
    }
    if version.is_none() {
        let why = if app.index_loading() {
            t.reading_index
        } else {
            t.no_version_for_installation
        };
        shadowed(ui, why, FontId::proportional(14.0), k.muted, width, 1.0);
    }
    ui.add_space(10.0);
    let Some(build) = build else { return };
    let Some(Ok(notes)) = app.notes_of(&ctx, build) else {
        return;
    };
    let items: Vec<String> = notes
        .sections
        .iter()
        .flat_map(|s| &s.areas)
        .flat_map(|a| &a.items)
        .take(3)
        .cloned()
        .collect();
    for item in items {
        ui.add_space(2.0);
        ui.horizontal_top(|ui| {
            let (square, _) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
            let dot = Rect::from_min_size(square.min + vec2(2.0, 6.0), vec2(8.0, 8.0));
            ui.painter()
                .rect_filled(dot.translate(vec2(2.0, 2.0)), 0.0, Color32::BLACK);
            ui.painter().rect_filled(dot, 0.0, k.accent);
            shadowed_rows(
                ui,
                headline(&item),
                FontId::proportional(15.0),
                k.text,
                ui.available_width(),
                1.0,
                2,
            );
        });
    }
    ui.add_space(8.0);
    if ui.add(Button::new(t.all_news)).clicked() {
        app.news_version = Some(build.version.clone());
        app.screen = Screen::News;
    }
}

/// The friends online, at the right of home, read from the hub with the game's session. Nothing
/// is drawn without an account or while none of them plays.
pub fn friends_panel(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = app.t;
    let k = tokens();
    let friends: Vec<Friend> = match app.friends.state() {
        Friends::Ready(list) => list.iter().filter(|f| f.online).cloned().collect(),
        _ => return,
    };
    if friends.is_empty() || rect.height() < 80.0 {
        return;
    }
    let mut join = None;
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(rect);
        widgets::surface(ui, Surface::Glass, 12.0, |ui| {
            ui.set_width(rect.width() - 24.0);
            ui.label(
                theme::pixel_text(&fill(t.friends_online, &[&friends.len().to_string()]), 15.0)
                    .color(k.muted),
            );
            for (n, friend) in friends.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (head, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    widgets::raised(ui.painter(), head, k.earth(n % 2));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(&friend.name);
                        if let Some(activity) = &friend.activity {
                            ui.label(theme::faint(activity));
                        }
                    });
                    if friend.joinable {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(Button::new(t.join).small()).clicked() {
                                join = Some(friend.clone());
                            }
                        });
                    }
                });
            }
        });
    });
    // Friends play on the official network: its installation's game joins them at start
    if let Some(friend) = join {
        app.join(ui.ctx(), &friend.account, &friend.name);
    }
}

/// The columns and rows of the chunk a download builds.
const CHUNK: (usize, usize) = (16, 8);

/// The block at `column`, `row` (from the top) of the chunk: grass on top, dirt under it, stone
/// below, of a shade that changes from block to block as in the game.
fn block(column: usize, row: usize) -> Color32 {
    let k = tokens();
    match row {
        0 => k.earth(0),
        1 | 2 => k.earth(1),
        _ => {
            let shade = ((column * 7 + row * 13) % 5) as f32 / 5.0;
            theme::mix(k.earth(3), k.bevel_lo, 0.08 + shade * 0.22)
        }
    }
}

/// How many blocks of the chunk `fraction` of the download lays: the chunk grows from its
/// bottom, a row after the other.
fn blocks_laid(fraction: f32) -> usize {
    let all = CHUNK.0 * CHUNK.1;
    ((fraction.clamp(0.0, 1.0) * all as f32).round() as usize).min(all)
}

/// Paints the chunk in `rect`, `laid` blocks of it laid.
pub(super) fn paint_chunk(painter: &egui::Painter, rect: Rect, laid: usize) {
    let (columns, rows) = CHUNK;
    let cell = vec2(rect.width() / columns as f32, rect.height() / rows as f32);
    for row in 0..rows {
        for column in 0..columns {
            // The laying order: the bottom row first, left to right
            let order = (rows - 1 - row) * columns + column;
            let at = Rect::from_min_size(
                rect.min + vec2(column as f32 * cell.x, row as f32 * cell.y),
                cell - vec2(1.0, 1.0),
            );
            if order < laid {
                let color = block(column, row);
                painter.rect_filled(at, 0.0, color);
                painter.rect_filled(
                    Rect::from_min_size(at.min, vec2(at.width(), 2.0)),
                    0.0,
                    theme::mix(color, Color32::WHITE, 0.18),
                );
            } else {
                painter.rect_filled(at, 0.0, theme::alpha(Color32::BLACK, 0.45));
            }
        }
    }
}

/// The download of `version` under way, as a chunk built block by block, its bottom right
/// corner at `corner`. Returns its height.
fn download_card(app: &mut App, ui: &mut Ui, version: &str, corner: Pos2) -> f32 {
    let t = app.t;
    let k = tokens();
    let Some(under) = under_way(app, version) else {
        return 0.0;
    };
    let french = app.french();
    let margin = 12.0;
    let grid = vec2(PLAY_WIDTH - 2.0 * margin, (PLAY_WIDTH - 2.0 * margin) / 2.0);
    let height = grid.y + 2.0 * margin + 92.0;
    let rect = Rect::from_min_max(corner - vec2(PLAY_WIDTH, height), corner);
    let mut cancel = false;
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        widgets::surface(ui, Surface::Glass, margin, |ui| {
            ui.set_width(grid.x);
            ui.set_height(height - 2.0 * margin);
            ui.spacing_mut().item_spacing.y = 6.0;
            let state = match under.stage {
                Stage::Verifying => t.stage_verify,
                Stage::Unpacking => t.stage_unpack,
                _ => t.installing_now,
            };
            ui.add(egui::Label::new(theme::faint(format!("{state} · {version}"))).truncate());
            let (area, _) = ui.allocate_exact_size(grid, Sense::hover());
            paint_chunk(ui.painter(), area, under.laid());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{:.0} % · {}",
                        under.fraction * 100.0,
                        theme::size(under.total.max(under.done), french)
                    ))
                    .color(k.text)
                    .size(13.0),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::faint(format!(
                        "{}/s",
                        theme::size(under.speed as u64, french)
                    )));
                });
            });
            ui.horizontal(|ui| {
                cancel = ui
                    .add(Button::new(t.cancel).small())
                    .on_hover_text(t.resumes_later)
                    .clicked();
                if under.speed > 1.0 && under.total > under.done {
                    let seconds = ((under.total - under.done) as f64 / under.speed) as u64;
                    ui.label(theme::faint(fill(
                        t.time_left,
                        &[&format!("{}:{:02}", seconds / 60, seconds % 60)],
                    )));
                }
            });
        });
    });
    if cancel {
        app.cancel_download(version);
    }
    height
}

/// The installations as cards, the chosen one raised, and the big button.
fn dock_row(app: &mut App, ui: &mut Ui, dock: Rect, id: &str, version: Option<&str>) {
    let t = app.t;
    let play_rect = Rect::from_min_max(pos2(dock.right() - PLAY_WIDTH, dock.top()), dock.max);
    let cards = Rect::from_min_max(
        pos2(dock.left() - 4.0, dock.top() - LIFT - 4.0),
        pos2(play_rect.left() - 16.0, dock.bottom() + 4.0),
    );
    let mut chosen = None;
    ui.scope_builder(UiBuilder::new().max_rect(cards), |ui| {
        egui::ScrollArea::horizontal()
            .id_salt("installation-cards")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    ui.add_space(4.0);
                    for installation in app.config.installations.clone() {
                        let (slot, response) =
                            ui.allocate_exact_size(vec2(CARD.x, cards.height()), Sense::click());
                        let selected = installation.id == id;
                        let lift = if selected { LIFT } else { 0.0 };
                        let card = Rect::from_min_size(
                            pos2(slot.left(), slot.bottom() - 4.0 - CARD.y - lift),
                            CARD,
                        );
                        install_card(app, ui, &installation, card, selected, response.hovered());
                        let response = response.on_hover_text(format!(
                            "{} · {}",
                            screens::track_label(app, &installation.track),
                            installation
                                .last_played
                                .map(|at| fill(t.last_played, &[&i18n::ago(t, at)]))
                                .unwrap_or_else(|| t.never_played.into())
                        ));
                        if response.clicked() {
                            chosen = Some(installation.id.clone());
                        }
                    }
                    ui.add_space(4.0);
                });
            });
    });
    if let Some(chosen) = chosen {
        app.config.selected = Some(chosen);
        app.save();
    }
    play_button(app, ui, play_rect, id, version);
}

fn install_card(
    app: &App,
    ui: &Ui,
    installation: &Installation,
    rect: Rect,
    selected: bool,
    hovered: bool,
) {
    let t = app.t;
    let k = tokens();
    let painter = ui.painter();
    let ring = if selected {
        k.accent
    } else if hovered {
        theme::mix(k.bevel_hi, k.text, 0.3)
    } else {
        k.bevel_hi
    };
    painter.rect_filled(rect.expand(if selected { 3.0 } else { 2.0 }), 0.0, ring);
    screens::cover(ui, installation.image, rect, 0);
    gradient(
        painter,
        rect,
        Color32::BLACK,
        &[(0.0, 0.0), (0.35, 0.0), (1.0, 0.85)],
    );
    painter.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(2.0, k.bevel_lo),
        egui::StrokeKind::Inside,
    );
    painter.text(
        pos2(rect.left() + 8.0, rect.bottom() - 22.0),
        Align2::LEFT_BOTTOM,
        &installation.name,
        FontId::proportional(14.0),
        k.text,
    );
    let version = app.version_of(&installation.id);
    let state = if app.game_of(&installation.id).is_some() {
        t.playing_short.to_string()
    } else {
        version.clone().unwrap_or_else(|| "…".into())
    };
    // What is missing, in a corner of the picture
    if version.as_ref().is_some_and(|v| !app.installed.contains(v)) {
        let galley = painter.layout_no_wrap(
            t.to_install.to_string(),
            FontId::proportional(11.5),
            k.accent_hi,
        );
        let tag = Rect::from_min_size(
            rect.left_top() + vec2(4.0, 4.0),
            galley.size() + vec2(10.0, 4.0),
        );
        painter.rect_filled(tag, 0.0, theme::alpha(theme::night(), 0.85));
        painter.galley(tag.min + vec2(5.0, 2.0), galley, k.accent_hi);
    }
    let clip = rect.shrink(4.0);
    painter.with_clip_rect(clip).text(
        pos2(rect.left() + 8.0, rect.bottom() - 6.0),
        Align2::LEFT_BOTTOM,
        state,
        FontId::proportional(12.0),
        theme::mix(k.muted, k.text, 0.3),
    );
}

/// The big button: play, install, or the state of what is under way.
fn play_button(app: &mut App, ui: &mut Ui, rect: Rect, id: &str, version: Option<&str>) {
    let t = app.t;
    let k = tokens();
    let running = app.game_of(id).is_some();
    let downloading = version.is_some_and(|v| app.download_of(v).is_some());
    let installed = version.is_some_and(|v| app.installed.iter().any(|i| i == v));
    let busy = running || downloading;
    let (label, under) = if running {
        (t.playing, None)
    } else if downloading {
        (t.installing, None)
    } else if installed || version.is_none() {
        (t.play, None)
    } else {
        let size = version
            .and_then(|v| app.build(v))
            .and_then(|b| b.file().map(|f| f.size))
            .map(|size| fill(t.size_to_download, &[&theme::size(size, app.french())]));
        (t.install_big, size)
    };
    let response = ui.interact(
        rect,
        egui::Id::unique("play-button"),
        if busy { Sense::hover() } else { Sense::click() },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !busy, label));
    let painter = ui.painter();
    let hovered = response.hovered() && !busy;
    let pressed = response.is_pointer_button_down_on() && !busy;
    if !busy {
        for n in 1..=3 {
            painter.rect_filled(
                rect.expand(n as f32 * 6.0),
                0.0,
                theme::alpha(k.accent, 0.07),
            );
        }
    }
    painter.rect_filled(rect.expand(2.0), 0.0, Color32::BLACK);
    let (fill_color, hi, lo, ink) = if busy {
        (
            k.accent_lo,
            theme::mix(k.accent_lo, k.accent, 0.4),
            theme::mix(k.accent_lo, Color32::BLACK, 0.5),
            k.accent_hi,
        )
    } else {
        (
            if hovered {
                theme::mix(k.accent, k.accent_hi, 0.3)
            } else {
                k.accent
            },
            k.accent_hi,
            k.accent_lo,
            theme::on_accent(),
        )
    };
    let (hi, lo) = if pressed { (lo, hi) } else { (hi, lo) };
    painter.add(widgets::bevel_shape(rect, Some(fill_color), hi, lo, 3.0));
    // The verb in the pixel font, as large as the button holds
    let mut size = 38.0;
    let mut galley = painter.layout_no_wrap(label.to_string(), theme::pixel_font(size), ink);
    while galley.size().x > rect.width() - 28.0 && size > 16.0 {
        size -= 2.0;
        galley = painter.layout_no_wrap(label.to_string(), theme::pixel_font(size), ink);
    }
    let shift = if pressed {
        vec2(0.0, 1.0)
    } else {
        egui::Vec2::ZERO
    };
    let lift = if under.is_some() { 9.0 } else { 0.0 };
    let at = rect.center() - galley.size() / 2.0 - vec2(0.0, lift) + shift;
    painter.galley(at.round(), galley, ink);
    if let Some(under) = under {
        painter.text(
            pos2(rect.center().x, rect.center().y + 18.0) + shift,
            Align2::CENTER_CENTER,
            under,
            FontId::proportional(13.0),
            theme::alpha(ink, 0.8),
        );
    }
    if response.clicked() {
        let ctx = ui.ctx().clone();
        app.play(&ctx, id);
    }
}

/// The message of the moment, over the hotbar.
pub fn toast(app: &mut App, ctx: &egui::Context) {
    let Some(toast) = &app.toast else { return };
    if std::time::Instant::now() > toast.until {
        app.toast = None;
        return;
    }
    let k = tokens();
    egui::Area::new(egui::Id::unique("toast"))
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -(BOTTOM + 10.0)))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let behind = ui.painter().add(egui::Shape::Noop);
            let inner = egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.set_max_width(560.0);
                    ui.label(
                        egui::RichText::new(&toast.text)
                            .color(k.text)
                            .font(FontId::proportional(14.0)),
                    );
                });
            let rect = inner.response.rect;
            let fill = if toast.error {
                theme::danger_surface()
            } else {
                k.raise
            };
            ui.painter().set(
                behind,
                widgets::bevel_shape(rect, Some(fill), k.bevel_hi, k.bevel_lo, k.bevel_width),
            );
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_evening_veil_is_darkest_at_night_and_gone_by_day() {
        assert_eq!(veil(12.0), 0.0);
        assert!(veil(19.5) > veil(12.0));
        assert!(veil(23.0) > veil(19.5));
        assert!(veil(3.0) >= veil(23.0));
        assert!(veil(7.0) < veil(3.0));
        // The veil never hides the picture
        for hour in 0..24 {
            assert!(veil(hour as f32) < 1.0);
        }
    }

    #[test]
    fn the_chunk_is_empty_at_the_start_and_whole_at_the_end_of_a_download() {
        assert_eq!(blocks_laid(0.0), 0);
        assert_eq!(blocks_laid(1.0), CHUNK.0 * CHUNK.1);
        assert!(blocks_laid(0.3) < blocks_laid(0.6));
        // A progress past its ends lays no block that does not exist
        assert_eq!(blocks_laid(1.5), CHUNK.0 * CHUNK.1);
        assert_eq!(blocks_laid(-1.0), 0);
    }

    #[test]
    fn each_screen_of_the_hotbar_has_its_own_key() {
        assert_eq!(SCREENS.len(), KEYS.len());
        for (n, screen) in SCREENS.iter().enumerate() {
            assert!(!SCREENS[n + 1..].contains(screen));
        }
    }
}
