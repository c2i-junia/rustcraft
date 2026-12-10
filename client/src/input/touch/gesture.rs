//! The rules of the touch controls, apart from the fingers that follow them: what a press is (a
//! tap, a long press or a drag), where the joystick walks, and which mouse button a tap or a long
//! press stands for.

use std::f32::consts::FRAC_PI_4;

use bevy::prelude::*;
use shared::players::{bow::full_draw_ms, melee::WeaponClass, spells::is_staff};
use shared::world::ItemId;
use web_time::Duration;

use crate::input::data::GameAction;

/// How long a finger held still is a long press.
pub const LONG_PRESS: Duration = Duration::from_millis(350);
/// The frames a long press lasts at least: a press seen in fewer is a tap whatever the clock
/// says, as a game that hitched between two frames did not see the finger held.
pub const LONG_PRESS_FRAMES: u32 = 3;
/// How far a finger goes from where it landed, in % of the window's height, and still taps or
/// long-presses: past it, the press is a drag.
pub const SLOP_VH: f32 = 2.5;

/// The radius of the joystick's ring, in % of the window's height.
pub const STICK_RADIUS_VH: f32 = 11.0;
/// The share of the ring around its middle where the joystick walks nowhere.
const DEAD_ZONE: f32 = 0.25;

/// What a finger still down is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Press {
    /// Down for a short time, moved little: a tap if it is let go now.
    #[default]
    Pending,
    /// Moved further than the slop before it was held long: a drag, which taps nothing.
    Dragged,
    /// Held still for `LONG_PRESS`: held until let go, wherever the finger goes after.
    Long,
}

impl Press {
    /// The press once the finger was down for `held` and `frames` frames and went `travel` at
    /// most from where it landed, `slop` being the travel of a tap. A drag stays a drag, and a
    /// long press a long press.
    pub fn advance(self, held: Duration, frames: u32, travel: f32, slop: f32) -> Self {
        match self {
            Self::Pending if travel > slop => Self::Dragged,
            Self::Pending if held >= LONG_PRESS && frames >= LONG_PRESS_FRAMES => Self::Long,
            press => press,
        }
    }

    /// Whether the finger let go now made a tap.
    pub fn taps(self) -> bool {
        self == Self::Pending
    }
}

/// The movement keys of the joystick pushed by `offset` from its middle, in window pixels (y
/// down), on a ring of `radius`: one of eight directions, the diagonals two keys; none within
/// its dead zone.
pub fn stick_actions(offset: Vec2, radius: f32) -> &'static [GameAction] {
    use GameAction::{MoveBackward, MoveForward, MoveLeft, MoveRight};
    const SECTORS: [&[GameAction]; 8] = [
        &[MoveRight],
        &[MoveForward, MoveRight],
        &[MoveForward],
        &[MoveForward, MoveLeft],
        &[MoveLeft],
        &[MoveBackward, MoveLeft],
        &[MoveBackward],
        &[MoveBackward, MoveRight],
    ];
    if offset.length() <= radius * DEAD_ZONE {
        return &[];
    }
    // counter-clockwise from the right, up being the forward
    let angle = (-offset.y).atan2(offset.x);
    let sector = (angle / FRAC_PI_4).round().rem_euclid(8.0) as usize;
    SECTORS[sector % 8]
}

/// Whether the joystick pushed by `offset` past its ring of `radius` sprints.
pub fn stick_sprints(offset: Vec2, radius: f32) -> bool {
    offset.length() > radius
}

/// Whether the item in the main hand, `main`, is used by holding the right button down, the off
/// hand holding `off`: a food eaten, what is drawn and let go (a bow, a crossbow, a throwing axe,
/// a splash potion), a staff charged, a shield raised, or a shield in the off hand behind a
/// weapon.
pub fn used_by_holding(main: Option<ItemId>, off: Option<ItemId>) -> bool {
    let Some(item) = main else {
        return false;
    };
    item.food_value().is_some()
        || full_draw_ms(item).is_some()
        || is_staff(item)
        || item == ItemId::Shield
        || (WeaponClass::of(main).melee() && off == Some(ItemId::Shield))
}

/// The button a tap clicks: the left one, a blow, at a creature within reach, and with the photo
/// camera raised, which it shoots; else the right one, which uses the item or places the block.
pub fn tap_button(aims_creature: bool, viewfinder_raised: bool) -> MouseButton {
    if aims_creature || viewfinder_raised {
        MouseButton::Left
    } else {
        MouseButton::Right
    }
}

/// The button a long press holds: the right one for an item used by holding it, and with the
/// photo camera raised, which it lowers; else the left one, which breaks the block aimed at or
/// strikes again and again.
pub fn long_press_button(used_by_holding: bool, viewfinder_raised: bool) -> MouseButton {
    if used_by_holding || viewfinder_raised {
        MouseButton::Right
    } else {
        MouseButton::Left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOP: f32 = 16.0;
    const RADIUS: f32 = 80.0;

    fn after(press: Press, ms: u64, frames: u32, travel: f32) -> Press {
        press.advance(Duration::from_millis(ms), frames, travel, SLOP)
    }

    #[test]
    fn a_short_still_press_taps_and_a_long_one_holds() {
        let short = LONG_PRESS / 2;
        let quick = after(Press::Pending, short.as_millis() as u64, 10, 0.0);
        assert!(quick.taps());
        let held = after(quick, LONG_PRESS.as_millis() as u64, 30, SLOP / 2.0);
        assert_eq!(held, Press::Long);
        assert!(!held.taps());
    }

    #[test]
    fn a_press_that_moves_is_a_drag_and_never_turns_long() {
        let dragged = after(Press::Pending, 10, 1, SLOP * 2.0);
        assert_eq!(dragged, Press::Dragged);
        let later = after(dragged, LONG_PRESS.as_millis() as u64 * 4, 100, 0.0);
        assert_eq!(later, Press::Dragged);
        assert!(!later.taps());
    }

    #[test]
    fn a_long_press_stays_held_when_the_finger_moves_after() {
        let long = after(Press::Pending, LONG_PRESS.as_millis() as u64, 30, 0.0);
        assert_eq!(after(long, 2000, 200, SLOP * 10.0), Press::Long);
    }

    /// A loaded machine may draw the frame after the finger landed seconds later: a tap stays
    /// a tap.
    #[test]
    fn a_hitch_between_two_frames_is_no_long_press() {
        let hitched = after(Press::Pending, 5000, LONG_PRESS_FRAMES - 1, 0.0);
        assert!(hitched.taps());
    }

    #[test]
    fn the_joystick_rests_within_its_dead_zone() {
        assert!(stick_actions(Vec2::ZERO, RADIUS).is_empty());
        assert!(stick_actions(Vec2::new(RADIUS / 10.0, 0.0), RADIUS).is_empty());
    }

    #[test]
    fn the_joystick_walks_the_way_it_is_pushed() {
        use GameAction::*;
        let push = |x: f32, y: f32| stick_actions(Vec2::new(x, y) * RADIUS, RADIUS);
        // up the screen is forward
        assert_eq!(push(0.0, -1.0), [MoveForward]);
        assert_eq!(push(0.0, 1.0), [MoveBackward]);
        assert_eq!(push(-1.0, 0.0), [MoveLeft]);
        assert_eq!(push(1.0, 0.0), [MoveRight]);
        let diagonal = push(0.7, -0.7);
        assert!(diagonal.contains(&MoveForward) && diagonal.contains(&MoveRight));
        // a little off the axis still walks straight
        assert_eq!(push(0.15, -1.0), [MoveForward]);
    }

    #[test]
    fn the_joystick_never_walks_two_opposite_ways() {
        use GameAction::*;
        for step in 0..360 {
            let angle = (step as f32).to_radians();
            let actions = stick_actions(Vec2::from_angle(angle) * RADIUS, RADIUS);
            assert!(!actions.is_empty(), "{step}°");
            for (a, b) in [(MoveForward, MoveBackward), (MoveLeft, MoveRight)] {
                assert!(!(actions.contains(&a) && actions.contains(&b)), "{step}°");
            }
        }
    }

    #[test]
    fn the_joystick_sprints_only_past_its_ring() {
        assert!(!stick_sprints(Vec2::new(0.0, -RADIUS * 0.9), RADIUS));
        assert!(stick_sprints(Vec2::new(0.0, -RADIUS * 1.2), RADIUS));
    }

    #[test]
    fn a_tap_strikes_a_creature_and_uses_the_item_elsewhere() {
        assert_eq!(tap_button(true, false), MouseButton::Left);
        assert_eq!(tap_button(false, false), MouseButton::Right);
        // the raised photo camera shoots
        assert_eq!(tap_button(false, true), MouseButton::Left);
    }

    #[test]
    fn a_long_press_breaks_unless_the_item_is_used_by_holding_it() {
        assert_eq!(long_press_button(false, false), MouseButton::Left);
        assert_eq!(long_press_button(true, false), MouseButton::Right);
    }

    #[test]
    fn every_food_is_used_by_holding_and_no_block_is() {
        let foods: Vec<ItemId> = ItemId::all()
            .filter(|item| item.food_value().is_some())
            .collect();
        assert!(!foods.is_empty());
        for food in foods {
            assert!(used_by_holding(Some(food), None), "{food:?}");
        }
        assert!(!used_by_holding(Some(ItemId::Dirt), None));
        assert!(!used_by_holding(None, Some(ItemId::Shield)));
    }

    #[test]
    fn a_shield_behind_a_weapon_is_raised_but_not_behind_a_tool() {
        let weapon = ItemId::all()
            .find(|&item| WeaponClass::of(Some(item)).melee())
            .unwrap();
        assert!(used_by_holding(Some(weapon), Some(ItemId::Shield)));
        assert!(!used_by_holding(Some(weapon), None));
        assert!(!used_by_holding(Some(ItemId::Dirt), Some(ItemId::Shield)));
    }
}
