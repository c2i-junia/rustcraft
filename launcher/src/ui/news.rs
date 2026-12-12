//! What the versions bring: the Patch notes tab (a card per version, then its full notes) and
//! the News page of the side bar (the newest versions, with a picture each).

use egui::{pos2, vec2, Align2, Rect, RichText, Sense, Ui};

use super::{
    assets::{self, Picture},
    play::{gradient, headline},
    theme::{self, c},
    widgets::{self, Button, Tone},
    App,
};
use crate::{
    i18n::fill,
    index::{compare_versions, Build, Channel},
    notes::Notes,
};

/// The cards of a grid: how many go in a row of `width`, and how wide each is.
pub fn grid_columns(width: f32, smallest: f32, gap: f32) -> (usize, f32) {
    let columns = (((width + gap) / (smallest + gap)).floor() as usize).max(1);
    let card = (width - gap * (columns as f32 - 1.0)) / columns as f32;
    (columns, card)
}

fn channel_pill(app: &App, ui: &mut Ui, channel: Channel) {
    match channel {
        Channel::Stable => widgets::pill(ui, app.t.channel_stable, Tone::Ok),
        Channel::Nightly => widgets::pill(ui, app.t.channel_nightly, Tone::Mode),
    };
}

/// The first points of `notes`, as headlines.
fn headlines(notes: &Notes, count: usize) -> Vec<String> {
    notes
        .sections
        .iter()
        .flat_map(|s| &s.areas)
        .flat_map(|a| &a.items)
        .take(count)
        .map(|item| headline(item).to_string())
        .collect()
}

/// A point of the notes and the sub-points its list held: the notes join an indented list to
/// its point with " - ".
fn split_item(item: &str) -> (&str, Vec<&str>) {
    let mut parts = item.split(" - ");
    let lead = parts.next().unwrap_or_default();
    (
        lead,
        parts.map(str::trim).filter(|p| !p.is_empty()).collect(),
    )
}

/// The builds that have notes, newest first.
fn with_notes(app: &App) -> Vec<Build> {
    app.builds()
        .into_iter()
        .filter(|b| b.notes_url.is_some())
        .collect()
}

/// The title of the notes of `build`.
fn title_of(app: &App, build: &Build) -> String {
    match build.channel {
        Channel::Nightly => fill(app.t.news_of_nightly, &[&build.day()]),
        Channel::Stable => fill(app.t.news_of_version, &[&build.version]),
    }
}

fn empty(app: &App, ui: &mut Ui) {
    let t = app.t;
    if app.index_loading() {
        ui.label(theme::muted(t.reading_index));
    } else if let Some(error) = &app.index_error {
        ui.label(theme::danger(format!("{}: {error}", t.index_unreachable)));
    } else {
        ui.label(theme::muted(t.no_notes));
    }
}

pub fn patch_notes(app: &mut App, ui: &mut Ui) {
    let builds = with_notes(app);
    if let Some(build) = app
        .notes_open
        .clone()
        .and_then(|v| builds.iter().find(|b| b.version == v).cloned())
    {
        return full_notes(app, ui, &build);
    }
    if builds.is_empty() {
        return empty(app, ui);
    }
    let ctx = ui.ctx().clone();
    let gap = 16.0;
    let height = 168.0;
    let (columns, width) = grid_columns(ui.available_width(), 250.0, gap);
    let mut open = None;
    for row in builds.chunks(columns) {
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        for (n, build) in row.iter().enumerate() {
            let rect = Rect::from_min_size(
                line.min + vec2(n as f32 * (width + gap), 0.0),
                vec2(width, height),
            );
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let response = ui.interact(
                rect,
                ui.scope_id().with(("notes", &build.version)),
                Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, &build.version)
            });
            let hovered = response.hovered();
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                0.0,
                if hovered {
                    c::SURFACE_HOVER
                } else {
                    c::SURFACE
                },
            );
            painter.rect_stroke(
                rect,
                0.0,
                egui::Stroke::new(2.0, if hovered { c::LINE_STRONG } else { c::LINE }),
                egui::StrokeKind::Inside,
            );
            let inner = rect.shrink(16.0);
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.set_clip_rect(inner);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    channel_pill(app, ui, build.channel);
                    ui.label(theme::faint(build.day()));
                });
                ui.add(
                    egui::Label::new(
                        RichText::new(&build.version)
                            .font(theme::display_font(17.0))
                            .color(c::FG_STRONG),
                    )
                    .truncate(),
                );
                match app.notes_of(&ctx, build) {
                    Some(Ok(notes)) => {
                        for line in headlines(notes, 3) {
                            ui.add(
                                egui::Label::new(RichText::new(line).color(c::FG_2).size(13.0))
                                    .truncate(),
                            );
                        }
                    }
                    Some(Err(_)) => {
                        ui.label(theme::faint(app.t.notes_unreachable));
                    }
                    None => {
                        ui.label(theme::faint(app.t.reading_notes));
                    }
                }
            });
            if response.clicked() {
                open = Some(build.version.clone());
            }
        }
        ui.add_space(gap);
    }
    if open.is_some() {
        app.notes_open = open;
    }
}

/// The whole notes of `build`, with a way back to the cards and to the versions beside it.
fn full_notes(app: &mut App, ui: &mut Ui, build: &Build) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    let builds = with_notes(app);
    let at = builds.iter().position(|b| b.version == build.version);
    let mut go: Option<Option<String>> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if ui.add(Button::new(t.all_patch_notes).small()).clicked() {
            go = Some(None);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let newer = at
                .and_then(|n| n.checked_sub(1))
                .and_then(|n| builds.get(n));
            if ui
                .add_enabled(newer.is_some(), Button::new(t.newer).small())
                .clicked()
            {
                go = newer.map(|b| Some(b.version.clone()));
            }
            let older = at.and_then(|n| builds.get(n + 1));
            if ui
                .add_enabled(older.is_some(), Button::new(t.older).small())
                .clicked()
            {
                go = older.map(|b| Some(b.version.clone()));
            }
        });
    });
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        channel_pill(app, ui, build.channel);
        ui.label(theme::faint(format!("{} · {}", build.version, build.day())));
    });
    ui.add_space(4.0);
    ui.add(egui::Label::new(theme::heading(&title_of(app, build))).wrap());
    ui.add_space(10.0);
    notes_body(app, ui, &ctx, build);
    if let Some(page) = &build.page_url {
        ui.add_space(12.0);
        if ui.add(Button::new(t.release_page).small()).clicked() {
            let _ = open::that(page);
        }
    }
    if let Some(target) = go {
        app.notes_open = target;
    }
}

/// The notes of `build`: a warning when its protocol changed, then its points, kind by kind and
/// area by area.
fn notes_body(app: &mut App, ui: &mut Ui, ctx: &egui::Context, build: &Build) {
    let t = app.t;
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
            egui::Frame::new()
                .fill(c::WARN_BG)
                .stroke(egui::Stroke::new(1.0, c::WARN_DOT))
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(t.protocol_changed).color(c::WARN));
                });
            ui.add_space(10.0);
        }
    }
    let width = ui.available_width().min(760.0);
    match app.notes_of(ctx, build).cloned() {
        None => {
            ui.label(theme::faint(t.reading_notes));
        }
        Some(Err(e)) => {
            ui.label(theme::danger(format!("{}: {e}", t.notes_unreachable)));
        }
        Some(Ok(notes)) => {
            if !notes.introduction.is_empty() {
                ui.scope(|ui| {
                    ui.set_max_width(width);
                    ui.label(RichText::new(&notes.introduction).color(c::FG_2));
                });
                ui.add_space(10.0);
            }
            for section in &notes.sections {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(&section.kind)
                        .font(theme::display_font(17.0))
                        .color(c::FG_STRONG),
                );
                ui.add_space(2.0);
                for area in &section.areas {
                    if !area.name.is_empty() {
                        ui.label(
                            RichText::new(area.name.to_uppercase())
                                .font(theme::display_font(11.0))
                                .color(c::FAINT),
                        );
                    }
                    for item in &area.items {
                        let (lead, details) = split_item(item);
                        ui.horizontal_top(|ui| {
                            let (square, _) =
                                ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
                            widgets::dot(ui.painter(), square.min + vec2(4.0, 9.0), c::ACCENT);
                            ui.vertical(|ui| {
                                ui.set_max_width(width - 22.0);
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.add(egui::Label::new(RichText::new(lead).color(c::FG)).wrap());
                                for detail in details {
                                    ui.horizontal_top(|ui| {
                                        ui.add_space(4.0);
                                        ui.label(RichText::new("–").color(c::FAINT));
                                        ui.add(
                                            egui::Label::new(RichText::new(detail).color(c::FG_2))
                                                .wrap(),
                                        );
                                    });
                                }
                            });
                        });
                    }
                    ui.add_space(8.0);
                }
            }
        }
    }
}

/// The News page: the newest versions, each with a picture, what it brings first, and a link
/// to its notes.
pub fn page(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    let ctx = ui.ctx().clone();
    ui.label(theme::heading(t.nav_news));
    ui.add_space(16.0);
    let builds: Vec<Build> = with_notes(app).into_iter().take(6).collect();
    if builds.is_empty() {
        return empty(app, ui);
    }
    let mut open = None;
    for (n, build) in builds.iter().enumerate() {
        let height = 176.0;
        let (rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width().min(980.0), height),
            Sense::hover(),
        );
        if !ui.is_rect_visible(rect) {
            ui.add_space(14.0);
            continue;
        }
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, c::SURFACE);
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(2.0, c::LINE),
            egui::StrokeKind::Inside,
        );
        let picture = Rect::from_min_size(
            rect.min + vec2(2.0, 2.0),
            vec2(300.0_f32.min(rect.width() * 0.4), height - 4.0),
        );
        assets::cover(ui, Picture::ALL[n % Picture::ALL.len()], picture);
        gradient(
            ui.painter(),
            picture,
            c::BG,
            &[(0.0, 0.0), (0.6, 0.0), (1.0, 0.6)],
        );
        ui.painter().text(
            picture.left_bottom() + vec2(12.0, -10.0),
            Align2::LEFT_BOTTOM,
            &build.version,
            theme::display_font(13.0),
            c::FG_STRONG,
        );
        let text = Rect::from_min_max(
            pos2(picture.right() + 20.0, rect.top() + 16.0),
            rect.max - vec2(20.0, 16.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
            ui.set_clip_rect(text);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                channel_pill(app, ui, build.channel);
                ui.label(theme::faint(build.day()));
            });
            ui.add(
                egui::Label::new(
                    RichText::new(title_of(app, build))
                        .font(theme::display_font(18.0))
                        .color(c::FG_STRONG),
                )
                .truncate(),
            );
            if let Some(Ok(notes)) = app.notes_of(&ctx, build) {
                for line in headlines(notes, 2) {
                    ui.add(egui::Label::new(RichText::new(line).color(c::FG_2)).truncate());
                }
            }
        });
        let button = Rect::from_min_size(
            pos2(text.left(), rect.bottom() - 16.0 - 32.0),
            vec2(0.0, 32.0),
        );
        let read = ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(button.min, vec2(text.width(), 32.0))),
            |ui| ui.add(Button::new(t.read_patch_notes).small()).clicked(),
        );
        if read.inner {
            open = Some(build.version.clone());
        }
        ui.add_space(14.0);
    }
    if let Some(version) = open {
        app.open_notes(&version);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_keeps_its_sub_points_apart_and_its_hyphens_whole() {
        let (lead, details) =
            split_item("Electricity goes aboard. - Motor: drives. - Co-op thruster");
        assert_eq!(lead, "Electricity goes aboard.");
        assert_eq!(details, ["Motor: drives.", "Co-op thruster"]);
        let (lead, details) = split_item("A well-made point");
        assert_eq!(lead, "A well-made point");
        assert!(details.is_empty());
    }

    #[test]
    fn a_grid_of_cards_never_spills_out_of_its_width() {
        for width in [200.0, 640.0, 960.0, 1064.0, 1800.0] {
            let (columns, card) = grid_columns(width, 250.0, 16.0);
            assert!(columns >= 1);
            let used = columns as f32 * card + (columns as f32 - 1.0) * 16.0;
            assert!(used <= width + 0.5, "{width}: {used}");
            // A card is never narrower than asked, unless one alone does not fit
            assert!(card >= 250.0 || columns == 1);
        }
    }
}
