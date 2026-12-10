//! The UI scale: it follows the height of the window, so that the UI keeps its size on screen.

use bevy::{prelude::*, window::PrimaryWindow};

use crate::ui::settings::{InterfaceSettings, UiScaleChoice};

/// The scales the UI can have.
pub const UI_SCALE_STEPS: [f32; 4] = [1.0, 1.5, 2.0, 3.0];

/// The smallest logical height of the window a forced scale leaves to the UI.
pub const MIN_LOGICAL_HEIGHT: f32 = 600.0;

/// The scale of the UI for a window of this logical height: 1 up to 1079 px, then one more half
/// every 360 px (1.5 at 1080, 2 at 1440, 3 at 2160).
pub fn auto_ui_scale(window_height: f32) -> f32 {
    ((window_height / 720. * 2.).floor() / 2.).max(1.)
}

/// The scale of the UI for the player's `choice` and a window of this logical height. A forced
/// scale is lowered to the largest step that keeps the logical height at `MIN_LOGICAL_HEIGHT`,
/// and never goes under 1.
pub fn ui_scale_for(choice: UiScaleChoice, window_height: f32) -> f32 {
    let Some(factor) = choice.factor() else {
        return auto_ui_scale(window_height);
    };
    UI_SCALE_STEPS
        .into_iter()
        .rev()
        .find(|&step| step <= factor && window_height / step >= MIN_LOGICAL_HEIGHT)
        .unwrap_or(1.)
}

/// The scale factor of the window of a phone or a tablet, from the one Android gives it (its
/// density: 2.625 on a phone of 420 dpi) and its height in pixels. Android's leaves a phone in
/// landscape about 410 logical px of height, where the screens of the game, laid out for
/// `MIN_LOGICAL_HEIGHT` and more, overflow: it is lowered to keep that height, never raised.
pub fn touch_scale_factor(physical_height: u32, native: f32) -> f32 {
    let fitting = physical_height as f32 / MIN_LOGICAL_HEIGHT;
    if fitting > 0.0 {
        native.min(fitting)
    } else {
        native
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, update_ui_scale);
    if crate::platform::IS_ANDROID {
        app.add_systems(Update, fit_touch_scale_factor.before(update_ui_scale));
    }
}

/// Gives the window of a phone or a tablet its `touch_scale_factor`. Written only when it
/// changes: a write of the window is a round trip to winit.
fn fit_touch_scale_factor(mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    let physical = window.resolution.physical_height();
    if physical == 0 {
        return;
    }
    let wanted = touch_scale_factor(physical, window.resolution.base_scale_factor());
    if window.resolution.scale_factor_override() != Some(wanted) {
        window.resolution.set_scale_factor_override(Some(wanted));
    }
}

/// Sets the `UiScale` from the logical height of the window and the player's choice, because
/// `UiScale` multiplies the scale factor of the window itself.
fn update_ui_scale(
    window: Single<&Window, With<PrimaryWindow>>,
    settings: Res<InterfaceSettings>,
    mut ui_scale: ResMut<UiScale>,
) {
    // `UiScale` has no `PartialEq`, so the value is compared, not the resource
    let scale = ui_scale_for(settings.ui_scale, window.height());
    if ui_scale.0 != scale {
        ui_scale.0 = scale;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_keeps_the_logical_height_the_screens_are_laid_out_for() {
        // a phone in landscape, at its density, and a tablet whose own factor leaves room
        for (height, native) in [
            (1080, 2.625),
            (1440, 3.5),
            (720, 2.0),
            (1600, 2.0),
            (1200, 1.5),
        ] {
            let factor = touch_scale_factor(height, native);
            assert!(
                height as f32 / factor >= MIN_LOGICAL_HEIGHT - 0.01,
                "{height} {native}"
            );
            assert!(
                factor <= native,
                "never larger than Android's: {height} {native}"
            );
        }
        assert_eq!(touch_scale_factor(1600, 2.0), 2.0, "a tablet keeps its own");
    }

    #[test]
    fn auto_scale_follows_the_window_height() {
        for (height, scale) in [
            (400., 1.),
            (600., 1.),
            (720., 1.),
            (900., 1.),
            (1079., 1.),
            (1080., 1.5),
            (1200., 1.5),
            (1440., 2.),
            (2160., 3.),
        ] {
            assert_eq!(auto_ui_scale(height), scale, "{height}");
        }
    }

    #[test]
    fn auto_scale_keeps_the_logical_height_at_least_600() {
        for height in 600..=2400 {
            let height = height as f32;
            assert!(height / auto_ui_scale(height) >= 600., "{height}");
        }
    }

    #[test]
    fn a_forced_scale_keeps_the_logical_height_at_least_600() {
        use UiScaleChoice::*;
        for (choice, height, scale) in [
            (X3, 2160., 3.),
            (X3, 1440., 2.),
            (X3, 1080., 1.5),
            (X2, 1080., 1.5),
            (X2, 1200., 2.),
            (X1_5, 900., 1.5),
            (X1_5, 720., 1.),
            (X1, 2160., 1.),
            (X3, 500., 1.),
            (Auto, 1080., 1.5),
        ] {
            assert_eq!(
                ui_scale_for(choice, height),
                scale,
                "{choice:?} at {height}"
            );
        }
        for choice in UiScaleChoice::ALL {
            for height in 600..=2400 {
                let height = height as f32;
                let scale = ui_scale_for(choice, height);
                // `Auto` is not held to the steps: it gives 2.5 from 1800 to 2159
                if choice != UiScaleChoice::Auto {
                    assert!(UI_SCALE_STEPS.contains(&scale), "{choice:?} at {height}");
                }
                assert!(
                    height / scale >= MIN_LOGICAL_HEIGHT,
                    "{choice:?} at {height}"
                );
            }
        }
    }
}
