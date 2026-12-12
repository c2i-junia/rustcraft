//! The sign-in screen, over the main area as the Minecraft Launcher's: log in, or create an
//! account, on the hub; then, for a new account, its recovery code. Never in the way of playing:
//! "Play without an account" closes it, and so does any page of the side bar.

use egui::{pos2, vec2, Rect, RichText, Sense, Ui, UiBuilder};

use super::{
    theme::{self, c},
    widgets::{self, Button},
    App, Job,
};
use crate::{
    account::{self, AccountFile, Failure, Field, Form, Problem, Session},
    i18n::{fill, Texts},
};

/// The width of the column of the forms.
const COLUMN: f32 = 380.0;

/// The screen while it is open.
pub struct SignIn {
    pub form: Form,
    pub username: String,
    pub password: String,
    pub confirm: String,
    /// The hub the account is made on or logged in to.
    pub hub: String,
    /// The fields that were typed in: a field shows its problem only then, or once sent.
    pub(super) touched: [bool; 3],
    /// What the hub refused, under its field or over the form.
    pub refused: Option<(Option<Field>, String)>,
    /// The request on its way.
    pub job: Option<Job<Result<Session, Failure>>>,
    /// The recovery code of the account just made, shown until written down.
    pub recovery: Option<String>,
    /// Puts the cursor in the first field at the next frame.
    focus: bool,
}

impl SignIn {
    pub fn new(form: Form) -> Self {
        Self {
            form,
            username: String::new(),
            password: String::new(),
            confirm: String::new(),
            hub: account::hub_url(),
            touched: [false; 3],
            refused: None,
            job: None,
            recovery: None,
            focus: true,
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn switch(&mut self, form: Form) {
        self.form = form;
        self.password.clear();
        self.confirm.clear();
        self.touched = [false; 3];
        self.refused = None;
        self.focus = true;
    }
}

/// What a problem of a typed field says.
fn problem_text(t: &Texts, problem: Problem) -> String {
    match problem {
        Problem::EnterUsername => t.enter_username.into(),
        Problem::EnterPassword => t.enter_password.into(),
        Problem::UsernameRules => t.username_rules.into(),
        Problem::PasswordShort => fill(t.password_rules, &[&account::MIN_PASSWORD.to_string()]),
        Problem::PasswordLong => fill(t.password_too_long, &[&account::MAX_PASSWORD.to_string()]),
        Problem::PasswordsDiffer => t.passwords_differ.into(),
    }
}

/// What the player is told of a failed call: the launcher's words for what it knows, the hub's
/// English sentence for the rest.
pub fn failure_text(t: &Texts, failure: &Failure, hub: &str) -> String {
    match failure {
        Failure::Refused { code, message } => match code.as_str() {
            "bad_credentials" => t.bad_credentials.into(),
            "username_taken" => t.username_taken.into(),
            "invalid_username" => t.username_rules.into(),
            "rate_limited" => t.rate_limited.into(),
            "signups_closed" => t.signups_closed.into(),
            _ if !message.is_empty() => message.clone(),
            _ => t.hub_malformed.into(),
        },
        Failure::Unreachable => fill(t.account_unreachable, &[account::host_of(hub)]),
        Failure::Malformed => t.hub_malformed.into(),
    }
}

/// Opens the screen on `form`, unless it is open.
pub fn open(app: &mut App, form: Form) {
    if app.sign_in.is_none() {
        app.sign_in = Some(SignIn::new(form));
    }
}

/// Takes the hub's answer when it came: the account is kept, or the refusal shown.
pub fn poll(app: &mut App) {
    let Some(screen) = app.sign_in.as_mut() else {
        return;
    };
    let Some(answer) = screen.job.as_ref().and_then(|job| job.poll()) else {
        return;
    };
    screen.job = None;
    let session = match answer {
        Ok(session) => session,
        Err(failure) => {
            let text = failure_text(app.t, &failure, &screen.hub);
            screen.refused = Some((failure.field(), text));
            return;
        }
    };
    let hub = screen.hub.clone();
    let saved = AccountFile::new(&hub, &session).and_then(|file| {
        account::save_everywhere(
            &file,
            &account::folders(&app.config, &app.layout),
            &app.layout,
        )
        .map(|()| file)
    });
    match saved {
        Ok(file) => {
            app.friends.signed_in(&file.username);
            screen.password.clear();
            screen.confirm.clear();
            match session.recovery_code {
                Some(code) => screen.recovery = Some(code),
                None => {
                    app.sign_in = None;
                    app.info(fill(app.t.logged_in_as, &[&file.username]));
                }
            }
        }
        Err(e) => {
            screen.refused = Some((None, format!("{}: {e}", app.t.account_save_failed)));
        }
    }
}

/// Logs out: the hub is told on a thread, and the session goes from every folder whatever it
/// answers, as the game does.
pub fn log_out(app: &mut App, ctx: &egui::Context) {
    let folders = account::folders(&app.config, &app.layout);
    if let Some(current) = crate::friends::read_account(&folders) {
        // nothing waits for the answer
        drop(Job::spawn(ctx, move || {
            account::log_out(&account::Http, &current.hub, &current.session);
        }));
    }
    match account::forget_everywhere(&folders) {
        Ok(()) => app.info(app.t.logged_out),
        Err(e) => app.error(format!("{}: {e}", app.t.account_save_failed)),
    }
    app.friends.signed_out();
}

/// Sends the form, when it can go.
fn submit(screen: &mut SignIn, ctx: &egui::Context) {
    screen.touched = [true; 3];
    if screen.busy()
        || !account::check(
            screen.form,
            &screen.username,
            &screen.password,
            &screen.confirm,
        )
        .is_empty()
    {
        return;
    }
    screen.refused = None;
    let (hub, form) = (screen.hub.clone(), screen.form);
    let (username, password) = (screen.username.clone(), screen.password.clone());
    screen.job = Some(Job::spawn(ctx, move || {
        account::sign_in(&account::Http, &hub, form, &username, &password)
    }));
}

/// The screen, in `rect` (the main area).
pub fn page(app: &mut App, ui: &mut Ui, rect: Rect) {
    let Some(mut screen) = app.sign_in.take() else {
        return;
    };
    let mut close = false;
    ui.painter().rect_filled(rect, 0.0, c::BG);
    let column = Rect::from_center_size(
        pos2(rect.center().x, rect.top()),
        vec2(COLUMN.min(rect.width() - 48.0), 0.0),
    );
    let column = Rect::from_min_max(
        pos2(column.left(), rect.top()),
        pos2(column.right(), rect.bottom()),
    );
    ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Centred upright when it fits, from the top when it does not
                let tall = match (screen.recovery.is_some(), screen.form) {
                    (true, _) => 380.0,
                    (false, Form::LogIn) => 480.0,
                    (false, Form::SignUp) => 670.0,
                };
                ui.add_space(((rect.height() - tall) / 2.0).max(24.0));
                if screen.recovery.is_some() {
                    close = recovery(app, ui, &mut screen);
                } else {
                    close = form(app, ui, &mut screen);
                }
                ui.add_space(4.0);
            });
    });
    if !close {
        app.sign_in = Some(screen);
    }
}

/// A field of the form: its label, the box, and its problem under it.
fn field(
    ui: &mut Ui,
    label: &str,
    text: &mut String,
    password: bool,
    error: Option<&str>,
    note: Option<&str>,
    focus: bool,
) -> egui::Response {
    widgets::label(ui, label);
    ui.add_space(2.0);
    let edit = egui::TextEdit::singleline(text)
        .password(password)
        .desired_width(ui.available_width())
        .margin(egui::Margin::symmetric(10, 8))
        .background_color(c::INSET);
    let response = ui.add(edit);
    if error.is_some() {
        ui.painter().rect_stroke(
            response.rect,
            0.0,
            egui::Stroke::new(1.5, c::DANGER_LINE),
            egui::StrokeKind::Outside,
        );
    }
    if focus {
        response.request_focus();
    }
    match (error, note) {
        (Some(error), _) => {
            ui.label(RichText::new(error).color(c::DANGER).size(12.5));
        }
        (None, Some(note)) => {
            ui.label(theme::faint(note).size(12.5));
        }
        _ => {}
    }
    ui.add_space(10.0);
    response
}

/// A line of text with a link after it.
fn link_line(ui: &mut Ui, text: &str, link: &str) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(theme::muted(text).size(13.5));
        clicked = ui
            .add(egui::Link::new(
                RichText::new(link).color(c::LINK).size(13.5),
            ))
            .clicked();
    });
    clicked
}

/// The log-in or sign-up form. `true` closes the screen.
fn form(app: &mut App, ui: &mut Ui, screen: &mut SignIn) -> bool {
    let t = app.t;
    let ctx = ui.ctx().clone();
    let busy = screen.busy();
    let sign_up = screen.form == Form::SignUp;
    ui.label(
        RichText::new(if sign_up {
            t.sign_up_title
        } else {
            t.sign_in_title
        })
        .font(theme::display_font(24.0))
        .color(c::FG_STRONG),
    );
    ui.add_space(4.0);
    ui.label(theme::muted(t.sign_in_intro).size(14.0));
    ui.add_space(18.0);

    let problems = account::check(
        screen.form,
        &screen.username,
        &screen.password,
        &screen.confirm,
    );
    let shown = |field: Field, index: usize| -> Option<String> {
        if let Some((Some(refused), text)) = &screen.refused {
            if *refused == field {
                return Some(text.clone());
            }
        }
        problems
            .iter()
            .find(|(f, _)| *f == field)
            .filter(|_| screen.touched[index])
            .map(|(_, problem)| problem_text(t, *problem))
    };
    let errors = [
        shown(Field::Username, 0),
        shown(Field::Password, 1),
        shown(Field::Confirm, 2),
    ];
    let password_note = fill(t.password_rules, &[&account::MIN_PASSWORD.to_string()]);
    let focus = std::mem::take(&mut screen.focus);
    let mut enter = false;
    ui.add_enabled_ui(!busy, |ui| {
        let before = (
            screen.username.clone(),
            screen.password.clone(),
            screen.confirm.clone(),
        );
        let name = field(
            ui,
            t.username,
            &mut screen.username,
            false,
            errors[0].as_deref(),
            sign_up.then_some(t.username_rules),
            focus,
        );
        let pass = field(
            ui,
            t.password,
            &mut screen.password,
            true,
            errors[1].as_deref(),
            sign_up.then_some(password_note.as_str()),
            false,
        );
        let mut last = pass.clone();
        if sign_up {
            last = field(
                ui,
                t.confirm_password,
                &mut screen.confirm,
                true,
                errors[2].as_deref(),
                None,
                false,
            );
        }
        if name.lost_focus() {
            screen.touched[0] = true;
        }
        if pass.lost_focus() {
            screen.touched[1] = true;
        }
        if sign_up && last.lost_focus() {
            screen.touched[2] = true;
        }
        enter = [&name, &pass, &last]
            .iter()
            .any(|r| r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        // A refusal of the hub stands until the player changes what it was about
        if before
            != (
                screen.username.clone(),
                screen.password.clone(),
                screen.confirm.clone(),
            )
        {
            screen.refused = None;
        }
    });
    if let Some((None, text)) = &screen.refused {
        ui.add_space(2.0);
        egui::Frame::new()
            .fill(c::DANGER_BG)
            .stroke(egui::Stroke::new(1.5, c::DANGER_LINE))
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(text).color(c::DANGER).size(13.5));
            });
        ui.add_space(12.0);
    }
    ui.add_space(4.0);
    let label = match (sign_up, busy) {
        (false, false) => t.log_in,
        (false, true) => t.logging_in,
        (true, false) => t.create_account,
        (true, true) => t.creating_account,
    };
    let send = ui
        .add_enabled(
            !busy,
            Button::primary(label).min_size(vec2(ui.available_width(), 44.0)),
        )
        .clicked();
    if send || enter {
        submit(screen, &ctx);
    }
    ui.add_space(14.0);
    let switch = if sign_up {
        link_line(ui, t.have_account, t.log_in_instead)
    } else {
        link_line(ui, t.no_account_yet, t.create_one)
    };
    if switch && !busy {
        screen.switch(if sign_up { Form::LogIn } else { Form::SignUp });
    }
    ui.add_space(18.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, c::LINE_SOFT);
    ui.add_space(12.0);
    let mut close = false;
    if ui
        .add(Button::new(t.play_without_account).small())
        .clicked()
    {
        close = true;
    }
    ui.add_space(6.0);
    ui.label(theme::faint(t.offline_still_works).size(12.5));
    ui.add_space(2.0);
    ui.label(theme::faint(fill(t.account_service, &[account::host_of(&screen.hub)])).size(12.0));
    close
}

/// The recovery code of the new account, until the player says it is written down. `true`
/// closes the screen.
fn recovery(app: &mut App, ui: &mut Ui, screen: &mut SignIn) -> bool {
    let t = app.t;
    let code = screen.recovery.clone().unwrap_or_default();
    ui.label(
        RichText::new(t.recovery_title)
            .font(theme::display_font(24.0))
            .color(c::FG_STRONG),
    );
    ui.add_space(6.0);
    ui.label(theme::muted(t.recovery_explain).size(14.0));
    ui.add_space(16.0);
    egui::Frame::new()
        .fill(c::INSET)
        .stroke(egui::Stroke::new(2.0, c::LINE))
        .inner_margin(egui::Margin::symmetric(14, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(&code)
                        .font(egui::FontId::monospace(20.0))
                        .color(c::ACCENT_HI),
                );
            });
        });
    ui.add_space(12.0);
    let copied = app.copied.is_some_and(|at| at.elapsed().as_secs() < 3);
    if ui
        .add(Button::new(if copied { t.copied } else { t.copy_code }).small())
        .clicked()
    {
        ui.ctx().copy_text(code);
        app.copied = Some(std::time::Instant::now());
    }
    ui.add_space(18.0);
    let done = ui
        .add(Button::primary(t.wrote_it_down).min_size(vec2(ui.available_width(), 44.0)))
        .clicked();
    if done {
        let name = app.friends.player().unwrap_or_default().to_string();
        app.info(fill(t.logged_in_as, &[&name]));
    }
    done
}
