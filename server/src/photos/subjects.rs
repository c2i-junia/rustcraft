//! What a print shows: the creatures in the frame of the shot, seen from the camera.

use bevy::math::{Quat, Vec3};
use shared::world::photos::Subject;

/// How far a creature may be and still be told in a print.
pub const SUBJECT_REACH: f32 = 160.0;
/// The least share of the frame's height a creature fills to be told: smaller, it is a speck.
pub const LEAST_SHARE: f32 = 0.03;
/// The most subjects a print tells.
pub const MOST_SUBJECTS: usize = 8;

/// A creature that may be in the frame: the name of its kind, the centre of its box and its
/// size.
pub struct Seen<'a> {
    pub mob: &'a str,
    pub centre: Vec3,
    pub size: Vec3,
}

/// The creatures of `seen` a camera at `eye`, turned by `rotation` (forward is -Z), sees in
/// its frame of field of view `fov` (vertical, in radians) and of `aspect` (width over height):
/// those whose centre is in the frame, near enough, big enough, and that `sight` says nothing
/// hides from the eye; the largest first.
pub fn subjects<'a>(
    eye: Vec3,
    rotation: Quat,
    fov: f32,
    aspect: f32,
    seen: impl IntoIterator<Item = Seen<'a>>,
    sight: impl Fn(Vec3, Vec3) -> bool,
) -> Vec<Subject> {
    let half_height = (fov / 2.0).tan();
    let to_camera = rotation.inverse();
    let mut found: Vec<Subject> = seen
        .into_iter()
        .filter(|mob| mob.centre.distance(eye) <= SUBJECT_REACH)
        .filter_map(|mob| {
            let at = to_camera * (mob.centre - eye);
            let depth = -at.z;
            if depth <= 0.1 {
                return None;
            }
            let x = at.x / (depth * half_height * aspect);
            let y = at.y / (depth * half_height);
            if x.abs() > 1.0 || y.abs() > 1.0 {
                return None;
            }
            // Its tallest side across the frame, as the camera sees it from there
            let share = mob.size.max_element() / (2.0 * depth * half_height);
            (share >= LEAST_SHARE && sight(eye, mob.centre)).then(|| Subject {
                mob: mob.mob.to_string(),
                share,
            })
        })
        .collect();
    found.sort_by(|a, b| b.share.total_cmp(&a.share));
    found.truncate(MOST_SUBJECTS);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(mob: &str, centre: Vec3) -> Seen<'_> {
        Seen {
            mob,
            centre,
            size: Vec3::new(0.9, 1.3, 0.9),
        }
    }

    const FOV: f32 = 0.7;

    #[test]
    fn a_creature_ahead_is_in_the_print_and_one_behind_or_aside_is_not() {
        // A camera at the origin looking north, -Z
        let found = subjects(
            Vec3::ZERO,
            Quat::IDENTITY,
            FOV,
            1.5,
            [
                seen("ahead", Vec3::new(0.0, 0.0, -6.0)),
                seen("behind", Vec3::new(0.0, 0.0, 6.0)),
                seen("aside", Vec3::new(20.0, 0.0, -6.0)),
                seen("above", Vec3::new(0.0, 30.0, -6.0)),
            ],
            |_, _| true,
        );
        let names: Vec<&str> = found.iter().map(|s| s.mob.as_str()).collect();
        assert_eq!(names, ["ahead"]);
    }

    #[test]
    fn the_camera_turned_sees_what_it_is_turned_to() {
        // Turned a quarter to the left, toward -X
        let turned = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let found = subjects(
            Vec3::ZERO,
            turned,
            FOV,
            1.5,
            [
                seen("west", Vec3::new(-8.0, 0.0, 0.0)),
                seen("north", Vec3::new(0.0, 0.0, -8.0)),
            ],
            |_, _| true,
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].mob, "west");
    }

    #[test]
    fn the_nearer_creature_fills_more_of_the_frame_and_comes_first() {
        let found = subjects(
            Vec3::ZERO,
            Quat::IDENTITY,
            FOV,
            1.5,
            [
                seen("far", Vec3::new(0.5, 0.0, -30.0)),
                seen("near", Vec3::new(-0.5, 0.0, -4.0)),
            ],
            |_, _| true,
        );
        assert_eq!(found[0].mob, "near");
        assert!(found[0].share > found[1].share);
    }

    #[test]
    fn a_creature_hidden_too_far_or_too_small_is_not_told() {
        let found = subjects(
            Vec3::ZERO,
            Quat::IDENTITY,
            FOV,
            1.5,
            [
                seen("hidden", Vec3::new(0.0, 0.0, -6.0)),
                seen("far", Vec3::new(0.0, 0.0, -(SUBJECT_REACH + 10.0))),
            ],
            |_, to| to.z > -5.0,
        );
        assert!(found.is_empty(), "{found:?}");
        // A narrower field makes a distant creature big enough
        let tiny = Seen {
            mob: "speck",
            centre: Vec3::new(0.0, 0.0, -100.0),
            size: Vec3::splat(0.3),
        };
        assert!(subjects(Vec3::ZERO, Quat::IDENTITY, 1.2, 1.5, [tiny], |_, _| true).is_empty());
        let tiny = Seen {
            mob: "speck",
            centre: Vec3::new(0.0, 0.0, -100.0),
            size: Vec3::splat(0.3),
        };
        assert_eq!(
            subjects(Vec3::ZERO, Quat::IDENTITY, 0.05, 1.5, [tiny], |_, _| true).len(),
            1
        );
    }
}
