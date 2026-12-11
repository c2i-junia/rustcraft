//! The widgets of the UI. Each widget file has a `pub(super) fn plugin(app: &mut App)`, which
//! `widgets_plugin` adds.

use bevy::prelude::*;

use crate::ui::settings::InterfaceSettings;
use crate::ui::theme;

pub mod button;
pub mod corner_button;
pub mod dev_pill;
pub mod dialog;
pub mod drawer;
pub mod focus;
pub mod friends_button;
pub mod hints;
pub mod list;
pub mod progress;
pub mod scale;
pub mod scroll;
pub mod segmented;
pub mod shortened;
pub mod slider;
pub mod slot;
pub mod soft_keyboard;
pub mod switch;
pub mod tabs;
pub mod text_field;
pub mod toast;
pub mod tooltip;

/// The bevel of a raised surface: light at the top and left, dark at the bottom and right.
pub(super) fn raised_bevel() -> BorderColor {
    BorderColor {
        top: theme::bevel_hi(),
        left: theme::bevel_hi(),
        bottom: theme::bevel_lo(),
        right: theme::bevel_lo(),
    }
}

/// The bevel of a recessed surface: dark at the top and left, light at the bottom and right.
pub(super) fn sunken_bevel() -> BorderColor {
    BorderColor {
        top: theme::bevel_lo(),
        left: theme::bevel_lo(),
        bottom: theme::bevel_hi(),
        right: theme::bevel_hi(),
    }
}

pub fn widgets_plugin(app: &mut App) {
    // `add_client` inserts the saved settings; this is for apps that do not
    app.init_resource::<InterfaceSettings>();
    button::plugin(app);
    dev_pill::plugin(app);
    crate::ui::fonts::plugin(app);
    dialog::plugin(app);
    drawer::plugin(app);
    focus::plugin(app);
    friends_button::plugin(app);
    list::plugin(app);
    progress::plugin(app);
    scale::plugin(app);
    segmented::plugin(app);
    shortened::plugin(app);
    slider::plugin(app);
    slot::plugin(app);
    soft_keyboard::plugin(app);
    switch::plugin(app);
    tabs::plugin(app);
    text_field::plugin(app);
    toast::plugin(app);
    tooltip::plugin(app);
}
