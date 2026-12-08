//! The marks of the blows the local player receives (`docs/design/combat.md`, B2): a short bar
//! on a ring around the reticle, on the side the blow came from (ahead at the top, behind at the
//! bottom), which follows its striker as the view turns and fades out. Red for a blow that hurt,
//! pale blue for one a guard stopped.

use bevy::prelude::*;
use shared::messages::PlayerId;
use shared::players::melee::StruckKind;
use shared::players::Player;

use crate::camera::CameraController;
use crate::mob::strikes::PlayerStruckSeen;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;

/// How many marks can show at once: the oldest gives its place to a new one.
const MARKS: usize = 4;
/// How far from the middle of the screen a mark is, and its length and thickness, in logical px.
const RADIUS: f32 = 52.0;
const LENGTH: f32 = 30.0;
const THICKNESS: f32 = 5.0;
/// How long a mark shows, fading out, in seconds.
const MARK_SECONDS: f32 = 0.9;
const HURT_RED: Color = Color::srgb(0.95, 0.15, 0.1);
const GUARD_BLUE: Color = Color::srgb(0.55, 0.78, 1.0);

/// A mark of a blow received, and where its striker is.
#[derive(Component, Debug)]
pub struct HitMark {
    striker: Option<PlayerId>,
    /// Where the blow came from, while the striker is not drawn.
    from: Vec3,
    /// The seconds since the blow, `MARK_SECONDS` once it faded.
    elapsed: f32,
    guarded: bool,
}

/// The side of the screen a blow coming from `toward` (from the eye) shows on, seen through a
/// camera turned by `view`: the angle from the top, clockwise, in radians; ahead when it comes
/// from straight above or below.
pub fn mark_angle(view: Quat, toward: Vec3) -> f32 {
    // In the space of the camera: -Z ahead, +X to the right
    let seen = view.inverse() * toward;
    let flat = Vec2::new(seen.x, -seen.z);
    if flat.length_squared() < 1e-6 {
        0.0
    } else {
        flat.x.atan2(flat.y)
    }
}

pub fn spawn_hit_marks(mut commands: Commands) {
    for _ in 0..MARKS {
        commands.spawn((
            HitMark {
                striker: None,
                from: Vec3::ZERO,
                elapsed: MARK_SECONDS,
                guarded: false,
            },
            Name::new("Hit mark"),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50.),
                top: percent(50.),
                width: px(LENGTH),
                height: px(THICKNESS),
                margin: UiRect {
                    left: px(-LENGTH / 2.0),
                    top: px(-THICKNESS / 2.0),
                    ..default()
                },
                ..default()
            },
            BackgroundColor(HURT_RED),
            UiTransform::IDENTITY,
            Visibility::Hidden,
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// Gives each blow received by the local player a mark, the oldest one.
pub fn mark_hits(
    mut struck: MessageReader<PlayerStruckSeen>,
    me: Query<&Player, With<CurrentPlayerMarker>>,
    players: Query<&Player>,
    mut marks: Query<&mut HitMark>,
) {
    let Ok(me) = me.single() else {
        struck.clear();
        return;
    };
    for PlayerStruckSeen(blow) in struck.read() {
        if blow.target != me.id || blow.striker == me.id || !blow.kind.is_blow() {
            continue;
        }
        let Some(mut mark) = marks
            .iter_mut()
            .max_by(|a, b| a.elapsed.total_cmp(&b.elapsed))
        else {
            return;
        };
        let striker = players.iter().find(|player| player.id == blow.striker);
        *mark = HitMark {
            striker: Some(blow.striker),
            from: striker.map_or(blow.at, |striker| striker.position),
            elapsed: 0.0,
            guarded: matches!(
                blow.kind,
                StruckKind::Parried
                    | StruckKind::ShieldDown
                    | StruckKind::PerfectParry
                    | StruckKind::GuardBroken
            ),
        };
    }
}

/// Places each mark on the side its striker is now, and fades it out.
pub fn show_hit_marks(
    time: Res<Time>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    players: Query<(&Player, &Transform)>,
    mut marks: Query<(
        &mut HitMark,
        &mut UiTransform,
        &mut BackgroundColor,
        &mut Visibility,
    )>,
) {
    let camera = camera.single().ok();
    for (mut mark, mut transform, mut colour, mut visibility) in &mut marks {
        if mark.elapsed >= MARK_SECONDS {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        mark.elapsed += time.delta_secs();
        let Some(camera) = camera else {
            continue;
        };
        if let Some((_, at)) = players
            .iter()
            .find(|(player, _)| Some(player.id) == mark.striker)
        {
            mark.from = at.translation;
        }
        let angle = mark_angle(camera.rotation(), mark.from - camera.translation());
        *transform = UiTransform {
            translation: Val2::px(RADIUS * angle.sin(), -RADIUS * angle.cos()),
            rotation: Rot2::radians(angle),
            ..UiTransform::IDENTITY
        };
        let fade = (1.0 - mark.elapsed / MARK_SECONDS).clamp(0.0, 1.0);
        let base = if mark.guarded { GUARD_BLUE } else { HURT_RED };
        colour.0 = base.with_alpha(fade * fade.sqrt());
        visibility.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn a_blow_shows_on_the_side_it_came_from_as_the_view_turns() {
        let ahead = Quat::IDENTITY;
        assert!(mark_angle(ahead, Vec3::NEG_Z).abs() < 1e-5);
        assert!((mark_angle(ahead, Vec3::X) - PI / 2.0).abs() < 1e-5);
        assert!((mark_angle(ahead, Vec3::NEG_X) + PI / 2.0).abs() < 1e-5);
        assert!((mark_angle(ahead, Vec3::Z).abs() - PI).abs() < 1e-5);
        // Turned a quarter to the left, a blow from ahead comes from the right
        let left = Quat::from_rotation_y(PI / 2.0);
        assert!((mark_angle(left, Vec3::NEG_Z) - PI / 2.0).abs() < 1e-5);
        // Looking down, a blow from ahead and below still shows ahead
        let down = Quat::from_rotation_x(-0.6);
        assert!(mark_angle(down, Vec3::new(0.0, -1.0, -2.0)).abs() < 1e-5);
        // From straight above: ahead
        assert_eq!(mark_angle(ahead, Vec3::Y), 0.0);
    }
}
