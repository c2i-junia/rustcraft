//! The corrections of the local player's prediction drawn smoothly (`docs/design/netcode-v2.md`,
//! §3). Where the server puts the player and where the client predicted it differ by a little
//! now and then (a push the client did not foresee): the simulation takes the server's place at
//! once, but the player is drawn from where it was, the gap shrinking over a few frames
//! (`VisualErrorOffset`). Only the picture is smoothed: the offset is drawn over the body and the
//! camera for one frame and taken off at the start of the next, as the held view of a blow is
//! (`blows::ViewHold`), so that the simulation, the aim and the inputs never see it.

use bevy::prelude::*;
use shared::players::Player;

use super::CurrentPlayerMarker;
use crate::camera::staging::CameraAway;
use crate::camera::CameraController;

/// How fast the gap of a correction is drawn away: it shrinks by a factor e every this many
/// seconds, to a hundredth in about 200 ms.
pub const VISUAL_ERROR_SECONDS: f32 = 0.045;
/// The farthest the player is drawn from where it is, in blocks: a correction that takes it
/// farther from where it was drawn is drawn at once.
pub const VISUAL_ERROR_SNAP: f32 = 4.0;
/// The square of the distance under which the gap is drawn no more (0.1 mm).
const VISUAL_ERROR_GONE: f32 = 1e-8;

/// How far from where it is simulated the local player is drawn: what is left of the gaps of
/// the corrections of its prediction.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct VisualErrorOffset(pub Vec3);

impl VisualErrorOffset {
    /// Takes in a correction that moved the player from `before` to `after`, each a position
    /// and the count of the player's teleports (`MovementState::teleport_epoch`): the player
    /// is still drawn where it was. A teleport between the two, or a correction that takes it
    /// more than `VISUAL_ERROR_SNAP` blocks from where it was drawn, is drawn at once.
    pub fn absorb(&mut self, before: (Vec3, u16), after: (Vec3, u16)) {
        let drawn = before.0 + self.0;
        self.0 = if before.1 != after.1 || drawn.distance(after.0) > VISUAL_ERROR_SNAP {
            Vec3::ZERO
        } else {
            drawn - after.0
        };
    }

    /// Shrinks the gap by `seconds` of time, to nothing once it is too small to see.
    pub fn decay(&mut self, seconds: f32) {
        self.0 *= (-seconds / VISUAL_ERROR_SECONDS).exp();
        if self.0.length_squared() < VISUAL_ERROR_GONE {
            self.0 = Vec3::ZERO;
        }
    }
}

/// What `draw_the_visual_error` drew for the frame, taken off at the start of the next: the
/// local player and its camera, each with the offset drawn. And the count of teleports of the
/// player it last drew.
#[derive(Resource, Default, Debug)]
pub struct DrawnVisualError {
    body: Option<(Entity, Vec3)>,
    camera: Option<(Entity, Vec3)>,
    epoch: Option<u16>,
}

/// Draws the local player and its camera `VisualErrorOffset` away from where they are for the
/// frame, once the gap shrank by the time of the frame. A teleport since the frame before, the
/// prediction's or the server's, leaves no gap. A camera away from the player
/// (`CameraAway`) stays where it is. Before the held view of a blow is drawn, which draws over
/// it.
pub fn draw_the_visual_error(
    time: Res<Time>,
    mut drawn: ResMut<DrawnVisualError>,
    away: Option<Res<CameraAway>>,
    mut player: Query<
        (Entity, &Player, &mut VisualErrorOffset, &mut Transform),
        With<CurrentPlayerMarker>,
    >,
    mut camera: Query<(Entity, &mut Transform), (With<CameraController>, Without<Player>)>,
) {
    let Ok((entity, player, mut offset, mut transform)) = player.single_mut() else {
        return;
    };
    let epoch = player.teleport_epoch;
    if drawn.epoch.replace(epoch).is_some_and(|last| last != epoch) {
        offset.0 = Vec3::ZERO;
    }
    offset.decay(time.delta_secs());
    if offset.0 == Vec3::ZERO {
        return;
    }
    transform.translation += offset.0;
    drawn.body = Some((entity, offset.0));
    if away.is_some_and(|away| away.0) {
        return;
    }
    if let Ok((camera, mut transform)) = camera.single_mut() {
        transform.translation += offset.0;
        drawn.camera = Some((camera, offset.0));
    }
}

/// Puts the local player and its camera back where they are, if they were drawn away the frame
/// before.
pub fn give_the_visual_error_back(
    mut drawn: ResMut<DrawnVisualError>,
    mut transforms: Query<&mut Transform>,
) {
    for (entity, offset) in [drawn.body.take(), drawn.camera.take()]
        .into_iter()
        .flatten()
    {
        if let Ok(mut transform) = transforms.get_mut(entity) {
            transform.translation -= offset;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn a_correction_is_drawn_from_where_the_player_was_drawn() {
        let mut offset = VisualErrorOffset::default();
        offset.absorb((Vec3::new(1.0, 0.0, 0.0), 0), (Vec3::new(1.3, 0.0, 0.0), 0));
        assert!(offset.0.abs_diff_eq(Vec3::new(-0.3, 0.0, 0.0), 1e-6));
        // A second one adds up: the player is still drawn where it was
        offset.absorb((Vec3::new(1.3, 0.0, 0.0), 0), (Vec3::new(1.5, 0.0, 0.0), 0));
        assert!(offset.0.abs_diff_eq(Vec3::new(-0.5, 0.0, 0.0), 1e-6));
        // An update that corrects nothing keeps it
        offset.absorb((Vec3::new(1.5, 0.0, 0.0), 0), (Vec3::new(1.5, 0.0, 0.0), 0));
        assert!(offset.0.abs_diff_eq(Vec3::new(-0.5, 0.0, 0.0), 1e-6));
    }

    #[test]
    fn a_teleport_or_a_jump_of_more_than_four_blocks_is_drawn_at_once() {
        let mut offset = VisualErrorOffset(Vec3::new(0.2, 0.0, 0.0));
        offset.absorb((Vec3::ZERO, 3), (Vec3::new(0.5, 0.0, 0.0), 4));
        assert_eq!(offset.0, Vec3::ZERO);
        let mut offset = VisualErrorOffset(Vec3::new(0.2, 0.0, 0.0));
        offset.absorb((Vec3::ZERO, 3), (Vec3::new(-4.0, 0.0, 0.0), 3));
        assert_eq!(offset.0, Vec3::ZERO, "4.2 blocks from where it was drawn");
        let mut offset = VisualErrorOffset(Vec3::new(0.2, 0.0, 0.0));
        offset.absorb((Vec3::ZERO, 3), (Vec3::new(-3.7, 0.0, 0.0), 3));
        assert!(offset.0.abs_diff_eq(Vec3::new(3.9, 0.0, 0.0), 1e-6));
    }

    #[test]
    fn the_gap_shrinks_by_e_every_45_ms_and_is_gone_once_out_of_sight() {
        let mut offset = VisualErrorOffset(Vec3::new(0.5, 0.0, 0.0));
        offset.decay(0.045);
        assert!((offset.0.x - 0.5 / std::f32::consts::E).abs() < 1e-6);
        // Frame by frame as at once
        let mut frames = VisualErrorOffset(Vec3::new(0.5, 0.0, 0.0));
        for _ in 0..3 {
            frames.decay(0.015);
        }
        assert!((frames.0.x - offset.0.x).abs() < 1e-6);
        // A hundredth of it within 210 ms, nothing within a second
        let mut offset = VisualErrorOffset(Vec3::new(0.5, 0.0, 0.0));
        offset.decay(0.21);
        assert!(offset.0.x < 0.005);
        offset.decay(0.79);
        assert_eq!(offset.0, Vec3::ZERO);
    }

    /// The local player and its camera, drawn away for the frame, are back where they are at
    /// the start of the next; a teleport leaves no gap.
    #[test]
    fn the_gap_is_drawn_for_one_frame_and_a_teleport_drops_it() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<DrawnVisualError>()
            .add_systems(First, give_the_visual_error_back)
            .add_systems(PostUpdate, draw_the_visual_error);
        let player = Player::new(1, "me".into(), Vec3::ZERO, Transform::default());
        let body = app
            .world_mut()
            .spawn((
                player,
                Transform::default(),
                CurrentPlayerMarker {},
                VisualErrorOffset(Vec3::new(0.0, 0.0, 0.5)),
            ))
            .id();
        let camera = app
            .world_mut()
            .spawn((
                Transform::from_xyz(0.0, 1.6, 0.0),
                CameraController::default(),
            ))
            .id();
        let at = |app: &App, entity| app.world().get::<Transform>(entity).unwrap().translation;

        // No time passed in the first frame: drawn the whole gap away
        app.update();
        assert_eq!(at(&app, body), Vec3::new(0.0, 0.0, 0.5));
        assert_eq!(at(&app, camera), Vec3::new(0.0, 1.6, 0.5));
        app.world_mut()
            .run_system_once(give_the_visual_error_back)
            .unwrap();
        assert_eq!(at(&app, body), Vec3::ZERO);
        assert_eq!(at(&app, camera), Vec3::new(0.0, 1.6, 0.0));

        // Teleported meanwhile: drawn where it is
        app.world_mut()
            .get_mut::<Player>(body)
            .unwrap()
            .teleport_epoch += 1;
        app.update();
        assert_eq!(at(&app, body), Vec3::ZERO);
        assert_eq!(
            app.world().get::<VisualErrorOffset>(body).unwrap().0,
            Vec3::ZERO
        );
    }
}
