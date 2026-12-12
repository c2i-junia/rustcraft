//! The camera as the players hold it (`shared::world::photos`, `docs/rfcs/camera.md`). A camera
//! in hand, the right button raises it to the eye: the screen becomes its viewfinder, a 3:2 frame
//! with nothing of the HUD (`viewfinder`); the wheel zooms through its focal lengths, the keys 1
//! to 6 load a film, the left button shoots. The shot is the screen of that frame, cropped to the
//! frame, developed on its film (`film`), and sent to the server as a JPEG (`capture`), which
//! prints it on a paper as a photo. The full-size shot is kept as a negative in the game folder.
//!
//! The prints the server sends (`prints`) are drawn into pictures: the icons of the photos in the
//! slots, the picture of their tooltip, the photo in hand at the bottom right of the screen, and
//! the prints hung on photo frames.

pub(crate) mod capture;
pub(crate) mod film;
mod prints;
mod viewfinder;

use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;

use crate::state::{GameSet, GameState};

#[cfg(test)]
pub(crate) use prints::HeldPrint;
pub use prints::{photo_of, print_lines, Prints};
#[cfg(test)]
pub(crate) use viewfinder::Part;
pub use viewfinder::Viewfinder;

pub fn photo_plugin(app: &mut App) {
    app.init_resource::<Viewfinder>()
        .init_resource::<Prints>()
        .init_resource::<capture::Darkroom>()
        .add_systems(
            OnEnter(GameState::Game),
            (viewfinder::spawn_viewfinder, prints::spawn_held_print),
        )
        .add_systems(OnExit(GameState::Game), reset)
        .add_systems(
            Update,
            (
                viewfinder::raise_and_lower,
                viewfinder::turn_the_rings,
                capture::shoot,
                capture::expose,
                capture::collect_developed,
                prints::receive_news,
            )
                .chain()
                .after(GameSet::UiMode)
                .before(GameSet::Simulation)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                viewfinder::draw_viewfinder,
                prints::make_pictures,
                prints::show_held_print,
                prints::place_hung_prints,
            )
                .chain()
                .after(GameSet::Reconciliation)
                .run_if(in_state(GameState::Game)),
        )
        // The HUD hides under the viewfinder for the frame's drawing only: the systems of the
        // next frame find it as they left it
        .add_systems(
            PostUpdate,
            viewfinder::hide_the_hud
                .after(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(First, viewfinder::show_the_hud_again);
}

/// A new game starts with the camera lowered, and no print.
fn reset(mut commands: Commands, mut zoom: ResMut<crate::camera::Zoom>) {
    commands.insert_resource(Viewfinder::default());
    commands.insert_resource(Prints::default());
    commands.insert_resource(capture::Darkroom::default());
    zoom.lens = None;
}
