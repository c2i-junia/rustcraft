//! Whether a dialog or a text field currently takes the player's inputs.

use bevy::{
    input_focus::InputFocus,
    prelude::{Component, Query, Res, ResMut, Resource, Visibility, With},
    text::EditableText,
};

/// A dialog that frees the cursor while it shows: every screen of the game that takes clicks (a
/// shop, the Workshop, the inventory...) has it on its root. A dialog shows unless its
/// `Visibility` is `Hidden`: one spawned without a `Visibility` of its own (`Inherited`) shows
/// too, which a screen that forgot `Visibility::Visible` once got wrong (the Workshop opened with
/// the cursor locked). The cursor stays free as long as one dialog shows.
#[derive(Component)]
#[require(Visibility)]
pub struct UiDialog;

#[derive(PartialEq, Eq, Clone, Copy, Resource)]
pub enum UIMode {
    Opened,
    Closed,
    /// When the focus is on a text field: the user is typing, and all other inputs shall be
    /// ignored
    Typing,
}

pub fn set_ui_mode(
    mut ui_mode: ResMut<UIMode>,
    visibility: Query<&Visibility, With<UiDialog>>,
    focus: Res<InputFocus>,
    editable: Query<(), With<EditableText>>,
) {
    if focus.get().is_some_and(|entity| editable.contains(entity)) {
        *ui_mode = UIMode::Typing;
        return;
    }
    if visibility.iter().any(|vis| *vis != Visibility::Hidden) {
        *ui_mode = UIMode::Opened;
        return;
    }
    *ui_mode = UIMode::Closed;
}

#[cfg(test)]
mod tests {
    use bevy::prelude::*;

    use super::*;

    fn mode(app: &App) -> UIMode {
        *app.world().resource::<UIMode>()
    }

    #[test]
    fn typing_is_the_focus_on_an_editable_text() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<InputFocus>()
            .insert_resource(UIMode::Closed)
            .add_systems(Update, set_ui_mode);
        let field = app.world_mut().spawn(EditableText::default()).id();
        let other = app.world_mut().spawn_empty().id();

        app.insert_resource(InputFocus::from_entity(field));
        app.update();
        assert!(mode(&app) == UIMode::Typing);

        app.insert_resource(InputFocus::from_entity(other));
        app.update();
        assert!(mode(&app) == UIMode::Closed);

        app.world_mut().resource_mut::<InputFocus>().clear();
        app.world_mut().spawn((UiDialog, Visibility::Visible));
        app.update();
        assert!(mode(&app) == UIMode::Opened);
    }

    #[test]
    fn a_dialog_without_a_visibility_of_its_own_frees_the_cursor_and_a_hidden_one_does_not() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<InputFocus>()
            .insert_resource(UIMode::Closed)
            .add_systems(Update, set_ui_mode);
        let hidden = app.world_mut().spawn((UiDialog, Visibility::Hidden)).id();
        app.update();
        assert!(mode(&app) == UIMode::Closed);

        // as the Workshop was spawned: no `Visibility` in its bundle
        let screen = app.world_mut().spawn(UiDialog).id();
        app.update();
        assert!(mode(&app) == UIMode::Opened);

        app.world_mut().despawn(screen);
        app.world_mut().despawn(hidden);
        app.update();
        assert!(mode(&app) == UIMode::Closed);
    }
}
