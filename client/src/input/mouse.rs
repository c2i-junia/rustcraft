use crate::input::touch::ActiveInput;
use crate::platform::IS_ANDROID;
use crate::state::GameState;
use crate::ui::hud::UIMode;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

/// Locks and hides the cursor while the player plays, frees it in a menu: a dialog in the game,
/// or any screen out of it. It runs in every state: a game left without a dialog open (the
/// connection lost, the server stopped or kicked the player) would otherwise leave the cursor
/// locked and hidden in the title menus, for good. The options are
/// written only when they change: bevy_winit grabs the cursor again through the windowing
/// system at each change of them, a round trip to the X server or the compositor that each
/// frame would otherwise pay. Played with the fingers, or on Android, the cursor is never
/// locked: there is none to lock, and a finger lands anywhere.
pub fn handle_mouse_system(
    mut cursors: Query<&mut CursorOptions, With<PrimaryWindow>>,
    ui_mode: Res<UIMode>,
    state: Res<State<GameState>>,
    active: Option<Res<ActiveInput>>,
) {
    // The window can be missing while the app is closing
    let Ok(mut cursor) = cursors.single_mut() else {
        return;
    };

    let is_playing = *state.get() == GameState::Game && *ui_mode == UIMode::Closed;
    let touch = IS_ANDROID || active.is_some_and(|active| active.is_touch());
    let grab_mode = if is_playing && !touch {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
    let visible = !is_playing;

    if cursor.grab_mode != grab_mode || cursor.visible != visible {
        cursor.grab_mode = grab_mode;
        cursor.visible = visible;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frames in which the cursor options changed, as bevy_winit sees them.
    #[derive(Resource, Default)]
    struct Changes(u32);

    fn count_changes(cursors: Query<(), Changed<CursorOptions>>, mut changes: ResMut<Changes>) {
        changes.0 += cursors.iter().count() as u32;
    }

    #[test]
    fn the_cursor_options_change_only_when_the_ui_mode_does() {
        let mut app = App::new();
        app.insert_resource(UIMode::Closed)
            .insert_resource(State::new(GameState::Game))
            .init_resource::<Changes>()
            .add_systems(Update, (handle_mouse_system, count_changes).chain());
        let window = app
            .world_mut()
            .spawn((PrimaryWindow, CursorOptions::default()))
            .id();
        let changes = |app: &mut App, frames: u32| {
            for _ in 0..frames {
                app.update();
            }
            std::mem::take(&mut app.world_mut().resource_mut::<Changes>().0)
        };

        assert_eq!(changes(&mut app, 1), 1, "spawned, then locked");
        let cursor = app.world().get::<CursorOptions>(window).unwrap();
        assert_eq!(
            (cursor.grab_mode, cursor.visible),
            (CursorGrabMode::Locked, false)
        );
        assert_eq!(
            changes(&mut app, 5),
            0,
            "the same options, not written again"
        );

        app.insert_resource(UIMode::Opened);
        assert_eq!(changes(&mut app, 5), 1, "freed in a menu, once");
    }

    /// A game left while playing, no dialog open (the connection lost, the server stopped):
    /// `UIMode` still says the player plays, but the title menus show the cursor, free.
    #[test]
    fn the_cursor_comes_back_in_the_title_menus() {
        let mut app = App::new();
        app.insert_resource(UIMode::Closed)
            .insert_resource(State::new(GameState::Game))
            .add_systems(Update, handle_mouse_system);
        let window = app
            .world_mut()
            .spawn((PrimaryWindow, CursorOptions::default()))
            .id();
        let options = |app: &App| {
            let cursor = app.world().get::<CursorOptions>(window).unwrap();
            (cursor.grab_mode, cursor.visible)
        };
        app.update();
        assert_eq!(options(&app), (CursorGrabMode::Locked, false));

        for state in [GameState::Menu, GameState::PreGameLoading] {
            app.insert_resource(State::new(state));
            app.update();
            assert_eq!(options(&app), (CursorGrabMode::None, true), "{state:?}");
        }
    }
}
