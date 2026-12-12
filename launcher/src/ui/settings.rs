//! The settings of the launcher: its language, what it does while a game runs, whether it shows
//! the nightlies, its folder, and what it is.

use egui::{vec2, RichText, Sense, Ui};

use super::{
    theme::{self, c},
    widgets::{self, Button},
    App,
};
use crate::{
    config::{AfterLaunch, Language},
    i18n::{self, fill},
    selfupdate,
};

/// A card of settings: its title, then its rows with a line between them.
fn card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let width = ui.available_width().min(760.0);
    egui::Frame::new()
        .fill(c::SURFACE)
        .stroke(egui::Stroke::new(2.0, c::LINE))
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(width - 36.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(
                RichText::new(title)
                    .font(theme::display_font(16.0))
                    .color(c::FG_STRONG),
            );
            ui.add_space(4.0);
            add(ui);
        });
    ui.add_space(16.0);
}

fn separator(ui: &mut Ui) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, c::LINE_SOFT);
    ui.add_space(4.0);
}

/// What a box to tick does, under it.
fn hint(ui: &mut Ui, text: &str) {
    ui.add_space(-4.0);
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 26,
            ..Default::default()
        })
        .show(ui, |ui| ui.label(theme::faint(text)));
}

/// A row: its name and what it does at the left, `control` at the right.
fn row(ui: &mut Ui, title: &str, hint: Option<&str>, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 280.0).max(200.0));
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).color(c::FG));
            if let Some(hint) = hint {
                ui.add(egui::Label::new(theme::faint(hint)).wrap());
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
}

pub fn page(app: &mut App, ui: &mut Ui) {
    let t = app.t;
    ui.label(theme::heading(t.nav_settings));
    ui.add_space(16.0);
    let before = app.config.settings.clone();
    let mut open_folder = false;

    card(ui, t.settings_launcher, |ui| {
        let s = &mut app.config.settings;
        row(ui, t.language, None, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // Right to left: the last first
            for (choice, label) in [
                (Some(Language::French), "Français"),
                (Some(Language::English), "English"),
                (None, t.language_system),
            ] {
                if ui
                    .add(Button::new(label).small().selected(s.language == choice))
                    .clicked()
                {
                    s.language = choice;
                }
            }
        });
        separator(ui);
        let mut keep_open = s.after_launch == AfterLaunch::KeepOpen;
        if widgets::check(ui, &mut keep_open, t.keep_open).changed() {
            s.after_launch = if keep_open {
                AfterLaunch::KeepOpen
            } else {
                AfterLaunch::Minimize
            };
        }
        hint(ui, t.keep_open_hint);
        separator(ui);
        widgets::check(ui, &mut s.show_nightly, t.show_nightly);
        hint(ui, t.show_nightly_hint);
    });

    card(ui, t.settings_folder, |ui| {
        row(
            ui,
            t.launcher_folder,
            Some(&app.layout.home.display().to_string()),
            |ui| {
                open_folder = ui.add(Button::new(t.open).small()).clicked();
            },
        );
    });

    card(ui, t.settings_about, |ui| {
        ui.label(
            RichText::new(format!("Rustcraft {} {}", t.launcher, selfupdate::VERSION)).color(c::FG),
        );
        if let Some(at) = app.index_read {
            ui.label(theme::faint(fill(
                t.index_read_ago,
                &[&(at.elapsed().as_secs() / 60).to_string()],
            )));
        }
        ui.label(theme::faint(t.fonts_credit));
    });

    if open_folder {
        let _ = std::fs::create_dir_all(&app.layout.home);
        let home = app.layout.home.clone();
        app.reveal(&home);
    }
    if app.config.settings.language != before.language {
        app.t = i18n::texts(app.config.settings.language);
    }
    if format!("{:?}", app.config.settings) != format!("{before:?}") {
        app.save();
    }
}
