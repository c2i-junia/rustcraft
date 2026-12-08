//! The sounds of the blows between players, in layers (`docs/design/combat.md`, B3): the whoosh
//! of each swing of a weapon, the local player's at its click and the others' as their arm
//! strikes; then, once the server confirms it (`PlayerStruck`), the impact on the armour the
//! target wears, the clash of a guard that stopped the blow, or the crack of one knocked down
//! or broken, and the chime of a perfect parry.
//! The others' are heard where they are.

use bevy::prelude::*;
use shared::players::armour::WornArmour;
use shared::players::melee::StruckKind;
use shared::players::Player;

use super::creatures::HEARING_DISTANCE;
use super::playback::PlaySound;
use super::sounds::{ImpactArmour, Sound};
use crate::mob::strikes::PlayerStruckSeen;
use crate::player::armour::Worn;
use crate::player::blows::Swung;
use crate::player::CurrentPlayerMarker;
use crate::portal::PortalCamera;

/// The sounds of a blow of `kind` on a player wearing `armour`, played together. A guard that
/// stops a blow also knocks, as each parry of a shield does (`Player::parries`). A wall splat
/// thuds, a tech whooshes; a momentum blow thuds over its impact, a plunge's shockwave cracks
/// over it, and a sweep whooshes over it. A stab in the back cracks as a critical blow, a hook
/// clashes and whooshes the guard aside, and a shove thuds. A blow dodged whooshes past, and one
/// on a spawn shield clashes.
pub fn blow_sounds(kind: StruckKind, armour: ImpactArmour) -> impl Iterator<Item = Sound> {
    let (sound, over) = match kind {
        StruckKind::Parried => (Sound::GuardClash, None),
        StruckKind::PerfectParry => (Sound::GuardClash, Some(Sound::ParryChime)),
        StruckKind::ShieldDown | StruckKind::GuardBroken => (Sound::GuardBreak, None),
        StruckKind::Critical
        | StruckKind::Riposte
        | StruckKind::Finisher
        | StruckKind::Held
        | StruckKind::Backstab => (Sound::Impact(armour), Some(Sound::CriticalHit)),
        StruckKind::Plain | StruckKind::Kill => (Sound::Impact(armour), None),
        // The body on the wall, and the armour it wears
        StruckKind::Splat => (Sound::SlamThud, Some(Sound::Impact(armour))),
        StruckKind::Tech => (Sound::DashWhoosh, None),
        // The weight of a body running into the blow
        StruckKind::Momentum => (Sound::Impact(armour), Some(Sound::SlamThud)),
        // The thud of the landing is the diver's (`player::air_moves`)
        StruckKind::Plunge => (Sound::Impact(armour), Some(Sound::CriticalHit)),
        StruckKind::Sweep => (Sound::Impact(armour), Some(Sound::DashWhoosh)),
        StruckKind::Hooked => (Sound::GuardClash, Some(Sound::DashWhoosh)),
        StruckKind::Shove => (Sound::SlamThud, None),
        StruckKind::Dodged => (Sound::DashWhoosh, None),
        StruckKind::Shielded => (Sound::GuardClash, None),
    };
    std::iter::once(sound).chain(over)
}

/// Plays the swings and the blows: the local player's own swing and the blows it takes here, the
/// rest where they are, if they are near enough to be heard.
pub fn play_blow_sounds(
    mut swung: MessageReader<Swung>,
    mut struck: MessageReader<PlayerStruckSeen>,
    players: Query<(&Player, &Transform, Option<&Worn>, Has<CurrentPlayerMarker>)>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let ears = cameras.iter().next().map(GlobalTransform::translation);
    let play = |sound, at: Vec3, local: bool| {
        if local {
            Some(PlaySound::here(sound))
        } else {
            ears.filter(|ears| ears.distance(at) <= HEARING_DISTANCE)
                .map(|_| PlaySound::at(sound, at))
        }
    };
    for swing in swung.read() {
        sounds.write_batch(play(Sound::Swing(swing.weight), swing.at, swing.local));
    }
    for PlayerStruckSeen(blow) in struck.read() {
        let target = players.iter().find(|(player, ..)| player.id == blow.target);
        let (at, worn, local) = match target {
            Some((player, transform, worn, local)) => {
                let worn = match (local, worn) {
                    (true, _) => player.inventory.worn(),
                    (false, Some(worn)) => worn.armour,
                    (false, None) => WornArmour::default(),
                };
                (transform.translation, worn, local)
            }
            None => (blow.at, WornArmour::default(), false),
        };
        for sound in blow_sounds(blow.kind, ImpactArmour::worn(worn)) {
            sounds.write_batch(play(sound, at, local));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::ItemId;

    #[test]
    fn a_blow_sounds_of_the_armour_its_target_wears_most_its_chestplate() {
        let worn = |items: [Option<ItemId>; 4]| ImpactArmour::worn(WornArmour(items));
        assert_eq!(worn([None; 4]), ImpactArmour::Flesh);
        assert_eq!(
            worn([None, Some(ItemId::LeatherChestplate), None, None]),
            ImpactArmour::Leather
        );
        assert_eq!(
            worn([None, Some(ItemId::IronChestplate), None, None]),
            ImpactArmour::Mail
        );
        assert_eq!(
            worn([None, Some(ItemId::BronzeChestplate), None, None]),
            ImpactArmour::Mail
        );
        assert_eq!(
            worn([None, Some(ItemId::EmberforgedChestplate), None, None]),
            ImpactArmour::Diamond
        );
        // The chestplate takes the blows, whatever the helmet
        assert_eq!(
            worn([
                Some(ItemId::DiamondHelmet),
                Some(ItemId::LeatherChestplate),
                None,
                None
            ]),
            ImpactArmour::Leather
        );
        // Without one, the hardest piece worn
        assert_eq!(
            worn([
                Some(ItemId::LeatherHelmet),
                None,
                Some(ItemId::IronLeggings),
                None
            ]),
            ImpactArmour::Mail
        );
    }

    #[test]
    fn a_guard_clashes_when_it_stops_a_blow_and_cracks_when_it_is_knocked_down() {
        let armour = ImpactArmour::Diamond;
        let sounds = |kind| blow_sounds(kind, armour).collect::<Vec<_>>();
        assert_eq!(sounds(StruckKind::Parried), [Sound::GuardClash]);
        assert_eq!(sounds(StruckKind::ShieldDown), [Sound::GuardBreak]);
        assert_eq!(
            sounds(StruckKind::Critical),
            [Sound::Impact(armour), Sound::CriticalHit]
        );
        assert_eq!(sounds(StruckKind::Kill), [Sound::Impact(armour)]);
    }

    #[test]
    fn a_perfect_parry_chimes_over_the_clash_and_a_broken_guard_cracks() {
        let armour = ImpactArmour::Flesh;
        let sounds = |kind| blow_sounds(kind, armour).collect::<Vec<_>>();
        assert_eq!(
            sounds(StruckKind::PerfectParry),
            [Sound::GuardClash, Sound::ParryChime]
        );
        assert_eq!(sounds(StruckKind::GuardBroken), [Sound::GuardBreak]);
        assert_eq!(
            sounds(StruckKind::Riposte),
            [Sound::Impact(armour), Sound::CriticalHit]
        );
    }

    #[test]
    fn a_momentum_blow_thuds_a_plunge_cracks_and_a_sweep_whooshes_over_the_impact() {
        let armour = ImpactArmour::Leather;
        let sounds = |kind| blow_sounds(kind, armour).collect::<Vec<_>>();
        assert_eq!(
            sounds(StruckKind::Momentum),
            [Sound::Impact(armour), Sound::SlamThud]
        );
        assert_eq!(
            sounds(StruckKind::Plunge),
            [Sound::Impact(armour), Sound::CriticalHit]
        );
        assert_eq!(
            sounds(StruckKind::Sweep),
            [Sound::Impact(armour), Sound::DashWhoosh]
        );
    }

    #[test]
    fn a_backstab_cracks_a_hook_clashes_and_whooshes_and_a_shove_thuds() {
        let armour = ImpactArmour::Mail;
        let sounds = |kind| blow_sounds(kind, armour).collect::<Vec<_>>();
        assert_eq!(
            sounds(StruckKind::Backstab),
            [Sound::Impact(armour), Sound::CriticalHit]
        );
        assert_eq!(
            sounds(StruckKind::Hooked),
            [Sound::GuardClash, Sound::DashWhoosh]
        );
        assert_eq!(sounds(StruckKind::Shove), [Sound::SlamThud]);
    }
}
