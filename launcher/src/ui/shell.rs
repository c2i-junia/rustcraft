//! The frame of the window: the side bar at the left (the player's account, the game and its
//! friends online, the news, the settings, the launcher's version), and for the game a header
//! with its title and its tabs over the page of the open tab.

use egui::{pos2, vec2, Align2, Rect, RichText, Sense, Ui, UiBuilder};

use super::{
    assets, installations, news, play, settings, signin,
    theme::{self, c},
    widgets::{self, Button},
    App, Page, Tab,
};
use crate::{
    config::BlockIcon,
    friends::{Friend, Friends},
    i18n::fill,
    selfupdate,
};

/// The width of the side bar.
pub const SIDEBAR: f32 = 220.0;
/// The height of the game's header: its title, then its tabs.
const HEADER: f32 = 100.0;
/// The space at the left and right of a page.
pub const GUTTER: f32 = 28.0;

/// The whole window, but the dialogs and the toast.
pub fn window(app: &mut App, ui: &mut Ui) {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(c::BG))
        .show(ui, |ui| {
            let full = ui.max_rect();
            let side = Rect::from_min_max(full.min, pos2(full.left() + SIDEBAR, full.bottom()));
            let main = Rect::from_min_max(pos2(side.right(), full.top()), full.max);
            sidebar(app, ui, side);
            ui.scope_builder(UiBuilder::new().max_rect(main), |ui| {
                ui.set_clip_rect(main);
                if app.sign_in.is_some() {
                    signin::page(app, ui, main);
                    return;
                }
                match app.page {
                    Page::Game => game(app, ui, main),
                    Page::News => padded(ui, main, |ui| news::page(app, ui)),
                    Page::Settings => padded(ui, main, |ui| settings::page(app, ui)),
                }
            });
        });
}

/// A page of the side bar: its gutters, and a scroll when it is taller than the window.
fn padded(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    let inner = Rect::from_min_max(
        pos2(rect.left() + GUTTER, rect.top() + 24.0),
        pos2(rect.right() - GUTTER, rect.bottom()),
    );
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                add(ui);
                ui.add_space(24.0);
            });
    });
}

/// The game's page: the header and its tabs, then the open tab.
fn game(app: &mut App, ui: &mut Ui, rect: Rect) {
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER));
    let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
    let painter = ui.painter();
    painter.rect_filled(header, 0.0, c::BG);
    painter.rect_filled(
        Rect::from_min_max(pos2(header.left(), header.bottom() - 1.0), header.max),
        0.0,
        c::LINE_SOFT,
    );
    ui.put(
        Rect::from_min_size(
            pos2(header.left() + GUTTER, header.top() + 20.0),
            vec2(190.0, 31.0),
        ),
        egui::Image::from_bytes("bytes://title.png", assets::TITLE)
            .fit_to_exact_size(vec2(190.0, 31.0))
            .texture_options(egui::TextureOptions::NEAREST),
    );
    let tabs = Rect::from_min_max(
        pos2(header.left() + GUTTER, header.bottom() - 40.0),
        pos2(header.right() - GUTTER, header.bottom()),
    );
    let t = app.t;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(tabs)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 28.0;
            for (tab, label) in [
                (Tab::Play, t.tab_play),
                (Tab::Installations, t.tab_installations),
                (Tab::PatchNotes, t.tab_patch_notes),
            ] {
                if widgets::tab(ui, label, app.tab == tab).clicked() {
                    app.tab = tab;
                    if tab == Tab::PatchNotes {
                        app.notes_open = None;
                    }
                }
            }
        },
    );
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.set_clip_rect(body);
        match app.tab {
            Tab::Play => play::tab(app, ui, body),
            Tab::Installations => {
                if app.form.is_some() {
                    padded(ui, body, |ui| installations::form(app, ui));
                } else {
                    installations::tab(app, ui, body);
                }
            }
            Tab::PatchNotes => padded(ui, body, |ui| news::patch_notes(app, ui)),
        }
    });
}

/// A row of the side bar: an icon, a name, chosen or not.
fn nav_row(
    ui: &mut Ui,
    icon: impl FnOnce(&egui::Painter, Rect),
    label: &str,
    active: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, label));
    let painter = ui.painter();
    if active || response.hovered() {
        painter.rect_filled(rect, 0.0, c::SURFACE_2);
    }
    if active {
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
            0.0,
            c::ACCENT,
        );
    }
    icon(
        painter,
        Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(16.0, 16.0)),
    );
    painter.text(
        pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        if active {
            theme::medium_font(14.0)
        } else {
            theme::body_font(14.0)
        },
        if active || response.hovered() {
            c::FG_STRONG
        } else {
            c::FG_2
        },
    );
    response
}

/// The small title of a group of the side bar, as the admin's.
fn group_label(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(
            RichText::new(text.to_uppercase())
                .font(theme::display_font(11.0))
                .color(c::FAINT),
        );
    });
}

fn sidebar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = app.t;
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, c::SIDE);
    painter.rect_filled(
        Rect::from_min_max(pos2(rect.right() - 1.0, rect.top()), rect.max),
        0.0,
        c::SURFACE_2,
    );
    let inner = Rect::from_min_max(
        pos2(rect.left() + 14.0, rect.top() + 18.0),
        pos2(rect.right() - 14.0, rect.bottom() - 16.0),
    );
    let foot_height = foot_height(app);
    let lower = 2.0 * 39.0 + foot_height + 12.0;
    let upper = Rect::from_min_max(inner.min, pos2(inner.right(), inner.bottom() - lower));
    let bottom = Rect::from_min_max(pos2(inner.left(), upper.bottom() + 12.0), inner.max);

    ui.scope_builder(UiBuilder::new().max_rect(upper), |ui| {
        ui.set_clip_rect(upper.expand2(vec2(2.0, 0.0)));
        ui.spacing_mut().item_spacing.y = 3.0;
        account(app, ui);
        ui.add_space(14.0);
        let game = nav_row(
            ui,
            |p, r| widgets::paint_icon(p, r, BlockIcon::Grass),
            t.nav_game,
            app.page == Page::Game,
        );
        if game.clicked() {
            app.page = Page::Game;
            close_sign_in(app);
        }
        friends(app, ui);
    });

    ui.scope_builder(UiBuilder::new().max_rect(bottom), |ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        for (page, glyph, label) in [
            (Page::News, &widgets::GLYPH_NEWS, t.nav_news),
            (Page::Settings, &widgets::GLYPH_SETTINGS, t.nav_settings),
        ] {
            let active = app.page == page;
            let row = nav_row(
                ui,
                |p, r| {
                    widgets::paint_glyph(p, r, glyph, if active { c::FG_STRONG } else { c::MUTED })
                },
                label,
                active,
            );
            if row.clicked() {
                app.page = page;
                close_sign_in(app);
            }
        }
        ui.add_space(9.0);
        foot(app, ui);
    });
}

/// A page of the side bar closes the sign-in screen, unless its request is on its way.
fn close_sign_in(app: &mut App) {
    if app.sign_in.as_ref().is_some_and(|s| !s.busy()) {
        app.sign_in = None;
    }
}

/// The player: the account the game is logged in to, or a way to log in. Signed in, a click
/// opens its menu (manage, log out); signed out, the sign-in screen.
fn account(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    let player = app.friends.player().map(str::to_string);
    let open = app.sign_in.is_some();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
    let label = player.clone().unwrap_or_else(|| t.log_in_hint.to_string());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let painter = ui.painter();
    if response.hovered() || open {
        painter.rect_filled(rect, 0.0, c::SURFACE_2);
    }
    let head = Rect::from_min_size(pos2(rect.left() + 4.0, rect.top() + 4.0), vec2(40.0, 40.0));
    painter.rect_filled(head, 0.0, c::INSET);
    painter.rect_stroke(
        head,
        0.0,
        egui::Stroke::new(
            2.0,
            if player.is_none() && (response.hovered() || open) {
                c::ACCENT_EDGE
            } else {
                c::LINE
            },
        ),
        egui::StrokeKind::Inside,
    );
    let initial = player
        .as_deref()
        .and_then(|p| p.chars().next())
        .map(|ch| ch.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    painter.text(
        head.center(),
        Align2::CENTER_CENTER,
        initial,
        theme::display_font(20.0),
        if player.is_some() {
            c::ACCENT_HI
        } else {
            c::FAINT
        },
    );
    let left = head.right() + 10.0;
    let width = rect.right() - left - 18.0;
    let clip = Rect::from_min_max(
        pos2(left, rect.top()),
        pos2(rect.right() - 18.0, rect.bottom()),
    );
    let (name, name_color, line, line_color) = match &player {
        Some(name) => (name.clone(), c::FG_STRONG, t.account_signed_in, c::FAINT),
        None => (t.not_signed_in.to_string(), c::FG_2, t.log_in, c::ACCENT_HI),
    };
    let galley = painter.layout(name, theme::medium_font(14.0), name_color, width);
    painter
        .with_clip_rect(clip)
        .galley(pos2(left, rect.top() + 6.0), galley, name_color);
    painter.with_clip_rect(clip).text(
        pos2(left, rect.top() + 26.0),
        Align2::LEFT_TOP,
        line,
        theme::body_font(12.0),
        line_color,
    );
    // A chevron: the block opens something
    painter.text(
        pos2(rect.right() - 8.0, rect.center().y),
        Align2::CENTER_CENTER,
        if player.is_some() { "▾" } else { "›" },
        theme::body_font(14.0),
        c::MUTED,
    );
    if player.is_none() {
        if response.clicked() {
            signin::open(app, crate::account::Form::LogIn);
        }
        return;
    }
    if std::mem::take(&mut app.open_account_menu) {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&response));
    }
    let mut log_out = false;
    egui::Popup::menu(&response)
        .frame(widgets::menu_frame())
        .width(rect.width())
        .show(|ui| {
            if widgets::menu_item(ui, t.manage_account, false).clicked() {
                let _ = open::that(crate::account::MANAGE_URL);
            }
            if widgets::menu_item(ui, t.log_out, true).clicked() {
                log_out = true;
            }
        });
    if log_out {
        signin::log_out(app, ui.ctx());
    }
}

/// The friends online, under the game: a Join button each, which plays the version of the
/// official server on the selected installation and joins them at start. Hidden without an account or while none plays.
fn friends(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    let online: Vec<Friend> = match app.friends.state() {
        Friends::Ready(list) if app.friends.player().is_some() => {
            list.iter().filter(|f| f.online).cloned().collect()
        }
        _ => return,
    };
    if online.is_empty() {
        return;
    }
    ui.add_space(14.0);
    group_label(ui, &fill(t.friends_online, &[&online.len().to_string()]));
    let mut join = None;
    egui::ScrollArea::vertical()
        .id_salt("friends")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for friend in &online {
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                let painter = ui.painter();
                widgets::dot(
                    painter,
                    pos2(rect.left() + 14.0, rect.top() + 12.0),
                    c::OK_DOT,
                );
                // The button as wide as its word, at the right
                let join_width = painter
                    .layout_no_wrap(t.join.to_string(), theme::display_font(12.0), c::FG)
                    .size()
                    .x
                    + 26.0;
                let right = if friend.joinable {
                    rect.right() - join_width - 4.0
                } else {
                    rect.right()
                };
                let text = Rect::from_min_max(
                    pos2(rect.left() + 26.0, rect.top()),
                    pos2(right - 4.0, rect.bottom()),
                );
                let clipped = painter.with_clip_rect(text);
                clipped.text(
                    pos2(text.left(), rect.top() + 4.0),
                    Align2::LEFT_TOP,
                    &friend.name,
                    theme::body_font(14.0),
                    c::FG,
                );
                if let Some(activity) = &friend.activity {
                    clipped.text(
                        pos2(text.left(), rect.top() + 22.0),
                        Align2::LEFT_TOP,
                        activity,
                        theme::body_font(11.5),
                        c::FAINT,
                    );
                }
                if friend.joinable {
                    let button = Rect::from_min_size(
                        pos2(rect.right() - join_width, rect.top() + 6.0),
                        vec2(join_width, 28.0),
                    );
                    let response = ui.put(
                        button,
                        Button::new(t.join)
                            .font(theme::display_font(12.0))
                            .min_size(button.size())
                            .hint(fill(t.join_hint, &[&friend.name])),
                    );
                    if response.clicked() {
                        join = Some(friend.clone());
                    }
                }
            }
        });
    if let Some(friend) = join {
        app.join(ui.ctx(), &friend.account, &friend.name);
    }
}

/// The downloads the open page does not show: those the Play tab's bar does not hold.
fn background_downloads(app: &App) -> Vec<String> {
    let shown = (app.page == Page::Game && app.tab == Tab::Play)
        .then(|| app.version_of(&app.selected()))
        .flatten();
    app.downloads
        .iter()
        .map(|d| d.version.clone())
        .filter(|v| Some(v) != shown.as_ref())
        .collect()
}

fn foot_height(app: &App) -> f32 {
    let mut height = 46.0;
    height += background_downloads(app).len() as f32 * 38.0;
    if app.updated
        || app.update.is_some()
        || (app.config.settings.check_updates
            && app.index.as_ref().and_then(selfupdate::newer).is_some())
    {
        height += 40.0;
    }
    if app.index_offline || (app.index.is_none() && app.index_error.is_some()) {
        height += 20.0;
    }
    height
}

/// The foot of the side bar: the downloads under way elsewhere, the launcher's own update, and
/// its version.
fn foot(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, c::LINE_SOFT);
    ui.add_space(8.0);
    let mut open = None;
    for version in background_downloads(app) {
        let Some(download) = app.download_of(&version) else {
            continue;
        };
        let fraction = download.progress.fraction();
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 35.0), Sense::click());
        let painter = ui.painter();
        painter.with_clip_rect(rect).text(
            pos2(rect.left() + 10.0, rect.top()),
            Align2::LEFT_TOP,
            fill(
                t.downloading_version,
                &[&version, &format!("{:.0}", fraction * 100.0)],
            ),
            theme::body_font(12.0),
            c::FG_2,
        );
        widgets::progress(
            painter,
            Rect::from_min_max(
                pos2(rect.left() + 10.0, rect.bottom() - 12.0),
                pos2(rect.right() - 10.0, rect.bottom() - 2.0),
            ),
            fraction,
        );
        if response.on_hover_text(t.show_download).clicked() {
            open = download.installation.clone();
        }
    }
    if let Some(id) = open {
        app.config.selected = Some(id);
        app.page = Page::Game;
        app.tab = Tab::Play;
    }
    if app.updated {
        if ui
            .add(
                Button::primary(t.restart_to_update)
                    .small()
                    .min_size(vec2(ui.available_width(), 32.0)),
            )
            .clicked()
        {
            let _ = selfupdate::restart();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    } else if let Some((progress, _)) = &app.update {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        widgets::progress(
            ui.painter(),
            rect.shrink2(vec2(10.0, 11.0)),
            progress.fraction(),
        );
    } else if let Some(entry) = app
        .index
        .as_ref()
        .filter(|_| app.config.settings.check_updates)
        .and_then(selfupdate::newer)
    {
        let label = fill(t.launcher_update, &[&entry.version]);
        if ui
            .add(
                Button::new(label)
                    .small()
                    .min_size(vec2(ui.available_width(), 32.0)),
            )
            .clicked()
        {
            app.start_update(&ctx);
        }
    }
    if app.index_offline || (app.index.is_none() && app.index_error.is_some()) {
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new(t.offline).color(c::WARN).size(12.0));
        });
    }
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(theme::faint(format!("{} {}", t.launcher, selfupdate::VERSION)).size(12.0));
    });
}

/// The message of the moment, at the bottom right of the window.
pub fn toast(app: &mut App, ctx: &egui::Context) {
    let Some(toast) = &app.toast else { return };
    if std::time::Instant::now() > toast.until {
        app.toast = None;
        return;
    }
    let (fill, line, ink) = if toast.error {
        (c::DANGER_BG, c::DANGER_LINE, c::DANGER)
    } else {
        (c::SURFACE, c::LINE, c::FG)
    };
    egui::Area::new(egui::Id::unique("toast"))
        .anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -112.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(fill)
                .stroke(egui::Stroke::new(2.0, line))
                .inner_margin(egui::Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(RichText::new(&toast.text).color(ink).size(14.0));
                });
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
}
