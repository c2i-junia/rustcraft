//! The two hands of a player: the main one, the right, holds the item of the selected hotbar
//! slot, and the off hand, the left, that of `inventory::OFFHAND_SLOT`. Each use of a hand by a
//! right click (a block placed, a door opened, a food eaten, a bucket filled) is counted
//! (`HandUses`): the client sees its own uses in its prediction, the others' in the updates of
//! the server, and swings the hand that was used.

use serde::{Deserialize, Serialize};

use super::inventory::OFFHAND_SLOT;

/// A hand of a player.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Hand {
    /// The right hand, which holds the item of the selected hotbar slot.
    #[default]
    Main,
    /// The left hand, which holds the item of `OFFHAND_SLOT`.
    Off,
}

impl Hand {
    pub const BOTH: [Hand; 2] = [Hand::Main, Hand::Off];

    /// The hand that holds the item of inventory slot `slot` while it is used.
    pub fn of_slot(slot: u32) -> Hand {
        if slot == OFFHAND_SLOT {
            Hand::Off
        } else {
            Hand::Main
        }
    }

    /// The index of the hand in an array of both (`BOTH`).
    pub fn index(self) -> usize {
        self as usize
    }
}

/// How many times each hand of a player was used by a right click, wrapping: what tells the
/// others which hand to swing, whatever updates they missed between two.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandUses {
    pub main: u8,
    pub off: u8,
}

impl HandUses {
    /// The uses of `hand`.
    pub fn of(self, hand: Hand) -> u8 {
        match hand {
            Hand::Main => self.main,
            Hand::Off => self.off,
        }
    }

    /// Counts a use of `hand`.
    pub fn count(&mut self, hand: Hand) {
        let uses = match hand {
            Hand::Main => &mut self.main,
            Hand::Off => &mut self.off,
        };
        *uses = uses.wrapping_add(1);
    }

    /// Whether `hand` was used since the uses were `before`.
    pub fn used_since(self, before: HandUses, hand: Hand) -> bool {
        self.of(hand) != before.of(hand)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_use_of_one_hand_is_seen_on_that_hand_only_even_when_the_count_wraps() {
        let mut uses = HandUses {
            main: 3,
            off: u8::MAX,
        };
        let before = uses;
        uses.count(Hand::Off);
        assert_eq!(uses.off, 0);
        assert!(uses.used_since(before, Hand::Off));
        assert!(!uses.used_since(before, Hand::Main));
        let before = uses;
        uses.count(Hand::Main);
        assert!(uses.used_since(before, Hand::Main));
        assert!(!uses.used_since(before, Hand::Off));
    }

    #[test]
    fn the_off_hand_slot_is_held_in_the_left_hand_and_the_others_in_the_right() {
        assert_eq!(Hand::of_slot(OFFHAND_SLOT), Hand::Off);
        assert_eq!(Hand::of_slot(0), Hand::Main);
        assert_eq!(Hand::of_slot(8), Hand::Main);
        assert_eq!(Hand::BOTH.map(Hand::index), [0, 1]);
    }
}
