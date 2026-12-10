//! The duel under crossing blades (`docs/rfcs/combat.md`, C1 to C5), played through the
//! server's ticks (`server::testing`): a perfect parry staggers its striker, who then takes a
//! riposte; an axe breaks a guard; the hits of a chain scale down and a team mate's blow counts
//! during the hitstun, where the classic rules leave the target untouchable for half a second.
//! And the living knockback (D1 to D3): a player thrown into a wall splats and takes a riposte,
//! and one that techs its landing is up at once, untouchable a moment. And the momentum strikes
//! (E1 to E3): a blow struck running hits harder, a dodge makes a blow swing for nothing, and the
//! shockwave of a plunge shakes the players near where it lands, not those farther. And the
//! arsenal (F): two chops of an axe break a full guard, its hook pulls a guard aside, a dagger
//! stabs twice as hard in the back and is thrown, a mace keeps its feet through its swing and
//! shakes the ground, a sword's sweep cuts the players beside its target, and the long guard of
//! a spear pushes back; none of it under the classic rules.

use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Transform};
use server::testing::{send_input, tick_app};
use server::ServerWorldMap;
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::constants::EYE_HEIGHT;
use shared::players::fencing::{self, Blow};
use shared::players::game_mode::MAX_HEALTH;
use shared::players::inventory::OFFHAND_SLOT;
use shared::players::melee;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{BlockId, ChunkMap, CombatStyle, ItemId, ItemStack, WorldRules};

/// The striker, its target two blocks north of it, and a team mate of the striker beside it.
const STRIKER: u64 = 1;
const TARGET: u64 = 2;
const MATE: u64 = 3;
const TICK_MS: u64 = 50;

fn standing(x: f32, z: f32) -> Vec3 {
    Vec3::new(x, 1.0 + PLAYER_HEIGHT / 2.0, z)
}

/// Where each player stands at the start, and after `Fight::place`.
fn home(id: u64) -> Vec3 {
    match id {
        STRIKER => standing(0.5, 0.5),
        TARGET => standing(0.5, -1.5),
        _ => standing(1.5, 0.5),
    }
}

fn stack(item_id: ItemId) -> ItemStack {
    ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb: 1,
    }
}

/// A stone floor whose top is at y = 1 and the three players on it, holding `held` (by id), under
/// `combat`.
struct Fight {
    app: App,
    time_ms: u64,
    /// Whether the target looks away from the striker, north, rather than at it.
    turned: bool,
}

impl Fight {
    fn new(combat: CombatStyle, held: [(u64, ItemId); 3]) -> Self {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 15, 31));
        chunks.set_underground(shared::world::depths::Underground::Shallow);
        chunks.fill_box(
            IVec3::new(-32, -16, -32),
            IVec3::new(31, 0, 31),
            BlockId::Stone,
        );
        chunks.take_changed_blocks();
        let mut world_map = ServerWorldMap {
            name: "crossed".into(),
            chunks,
            ..Default::default()
        };
        for (id, item) in held {
            let mut player = Player::new(id, format!("p{id}"), home(id), Transform::default());
            player.inventory.inner.insert(0, stack(item));
            world_map.players.insert(id, player);
        }
        let mut app = tick_app(world_map, 1000);
        let mut rules = WorldRules::default();
        rules.set("mob_spawning", false);
        rules.set("fall_damage", false);
        rules.set("natural_regen", false);
        rules.combat = combat;
        app.insert_resource(rules);
        let mut fight = Self {
            app,
            time_ms: 0,
            turned: false,
        };
        // On their feet
        fight.ticks(10, &[]);
        fight
    }

    fn player(&self, id: u64) -> &Player {
        &self.app.world().resource::<ServerWorldMap>().players[&id]
    }

    fn player_mut(&mut self, id: u64) -> &mut Player {
        self.app
            .world_mut()
            .resource_mut::<ServerWorldMap>()
            .into_inner()
            .players
            .get_mut(&id)
            .unwrap()
    }

    fn health(&self, id: u64) -> u32 {
        self.player(id).health
    }

    /// A stone wall across the north of the players, its cells at `z`, three blocks high.
    fn wall(&mut self, z: i32) {
        let world_map = self.app.world_mut().resource_mut::<ServerWorldMap>();
        world_map.into_inner().chunks.fill_box(
            IVec3::new(-4, 1, z),
            IVec3::new(4, 3, z),
            BlockId::Stone,
        );
    }

    /// Puts every player back where it started, still.
    fn place(&mut self) {
        for id in [STRIKER, TARGET, MATE] {
            let player = self.player_mut(id);
            player.position = home(id);
            player.velocity = Vec3::ZERO;
        }
    }

    /// One tick: each player of `buttons` presses its buttons, the others none, each looking at
    /// the target (the target at the striker).
    fn tick(&mut self, buttons: &[(u64, &[NetworkAction])]) {
        self.time_ms += TICK_MS;
        for id in [STRIKER, TARGET, MATE] {
            let toward = if id == TARGET { STRIKER } else { TARGET };
            let eye = self.player(id).position + Vec3::Y * EYE_HEIGHT;
            let at = if id == TARGET && self.turned {
                eye + Vec3::NEG_Z
            } else {
                self.player(toward).position
            };
            let inputs = buttons
                .iter()
                .filter(|(who, _)| *who == id)
                .flat_map(|(_, pressed)| pressed.iter().cloned())
                .collect();
            let input = PlayerFrameInput {
                time_ms: self.time_ms,
                delta_ms: TICK_MS,
                inputs,
                camera: Transform::from_translation(eye).looking_at(at, Vec3::Y),
                ..Default::default()
            };
            send_input(&mut self.app, id, input);
        }
        self.app.update();
    }

    fn ticks(&mut self, n: u32, buttons: &[(u64, &[NetworkAction])]) {
        for _ in 0..n {
            self.tick(buttons);
        }
    }
}

const LEFT: &[NetworkAction] = &[NetworkAction::LeftClick];
const RIGHT: &[NetworkAction] = &[NetworkAction::RightClick];

fn sword() -> u32 {
    ItemId::IronSword.attack_damage()
}

#[test]
fn a_perfect_parry_staggers_the_striker_who_then_takes_a_riposte() {
    let mut fight = Fight::new(
        CombatStyle::Crossed,
        [
            (STRIKER, ItemId::IronSword),
            (TARGET, ItemId::IronSword),
            (MATE, ItemId::Stick),
        ],
    );
    // The guard raised in the very tick the blow comes: half the damage, no posture lost
    fight.tick(&[(STRIKER, LEFT), (TARGET, RIGHT)]);
    let guarded = MAX_HEALTH - fencing::guarded_damage(sword());
    assert!(MAX_HEALTH - sword() < guarded && guarded < MAX_HEALTH);
    assert_eq!(fight.health(TARGET), guarded);
    let target = &fight.player(TARGET).fencing;
    assert_eq!(target.posture, fencing::MAX_POSTURE);
    assert_eq!(target.hitstun_ms, 0, "not stunned");
    let striker = &fight.player(STRIKER).fencing;
    assert!(striker.stagger_ms > 0, "staggered");
    assert!(striker.riposte_ms > 0);
    // Staggered, its blows strike nothing
    fight.place();
    fight.tick(&[(STRIKER, &[])]);
    fight.ticks(2, &[(STRIKER, LEFT)]);
    assert_eq!(fight.health(TARGET), guarded);
    // The guard lowered, the target strikes back: a riposte, half as much again
    fight.place();
    fight.tick(&[(TARGET, LEFT)]);
    let riposte = (sword() as f32 * fencing::RIPOSTE_FACTOR).round() as u32;
    assert_eq!(fight.health(STRIKER), MAX_HEALTH - riposte);
    assert!(fight.player(STRIKER).fencing.hitstun_ms > 0);
    // A guard up for long halves the damage too, staggers no one and loses posture
    let mut fight = Fight::new(
        CombatStyle::Crossed,
        [
            (STRIKER, ItemId::IronSword),
            (TARGET, ItemId::IronSword),
            (MATE, ItemId::Stick),
        ],
    );
    fight.ticks(6, &[(TARGET, RIGHT)]);
    fight.tick(&[(STRIKER, LEFT), (TARGET, RIGHT)]);
    assert_eq!(fight.health(TARGET), guarded);
    assert_eq!(fight.player(STRIKER).fencing.stagger_ms, 0);
    let posture = fight.player(TARGET).fencing.posture;
    assert_eq!(posture, fencing::MAX_POSTURE - Blow::Light.posture());
}

/// The striker's held blow, the target out of reach until it strikes: its tap at the press
/// swings at the air, then the button stays down `held` ticks and is let go with the target back
/// in place. Each tick the target holds `target`.
fn held_blow(fight: &mut Fight, held: u32, target: &'static [NetworkAction]) {
    fight.player_mut(TARGET).position = standing(0.5, -12.5);
    fight.ticks(held + 1, &[(STRIKER, LEFT), (TARGET, target)]);
    fight.place();
    fight.tick(&[(TARGET, target)]);
}

#[test]
fn two_chops_of_an_axe_break_a_full_guard_and_the_next_blow_is_a_riposte() {
    let mut fight = Fight::new(
        CombatStyle::Crossed,
        [
            (STRIKER, ItemId::IronAxe),
            (TARGET, ItemId::IronSword),
            (MATE, ItemId::Stick),
        ],
    );
    fight.ticks(6, &[(TARGET, RIGHT)]);
    // Held a second, let go: a chop, blocked, which drains more than half the posture
    held_blow(&mut fight, 20, RIGHT);
    let target = fight.player(TARGET);
    let after_one = target.health;
    assert!(after_one < MAX_HEALTH, "half of it goes through");
    let chop = fencing::posture_damage(Blow::Chop, true, false);
    assert!(chop > fencing::MAX_POSTURE / 2.0);
    assert_eq!(target.fencing.posture, fencing::MAX_POSTURE - chop);
    assert_eq!(target.fencing.stagger_ms, 0);
    // The second breaks it
    held_blow(&mut fight, 20, RIGHT);
    let target = fight.player(TARGET);
    assert!(target.health < after_one, "through the guard it breaks too");
    assert!(target.fencing.stagger_ms > 0, "broken");
    assert_eq!(target.fencing.posture, fencing::BROKEN_POSTURE);
    assert_eq!(target.fencing.guard_ms, 0, "the guard is down");
    // Staggered, it cannot raise it again
    fight.place();
    fight.tick(&[(TARGET, RIGHT)]);
    assert_eq!(fight.player(TARGET).fencing.guard_ms, 0);
    // The axe's next blow, once recharged, is a riposte: healed, the target lives through it
    let before = MAX_HEALTH;
    fight.player_mut(TARGET).health = before;
    let axe = ItemId::IronAxe.attack_damage();
    for _ in 0..30 {
        fight.place();
        fight.tick(&[(STRIKER, LEFT)]);
        if fight.health(TARGET) < before {
            break;
        }
        fight.tick(&[]);
    }
    let riposte = (axe as f32 * fencing::RIPOSTE_FACTOR).round() as u32;
    assert_eq!(fight.health(TARGET), before - riposte);
}

#[test]
fn the_hook_of_an_axe_pulls_a_raised_guard_aside_but_not_under_the_classic_rules() {
    for combat in [CombatStyle::Crossed, CombatStyle::Classic] {
        let mut fight = Fight::new(
            combat,
            [
                (STRIKER, ItemId::IronAxe),
                (TARGET, ItemId::IronSword),
                (MATE, ItemId::IronSword),
            ],
        );
        let shield = stack(ItemId::Shield);
        fight
            .player_mut(TARGET)
            .inventory
            .inner
            .insert(OFFHAND_SLOT, shield);
        fight.ticks(8, &[(TARGET, RIGHT)]);
        assert!(fight.player(TARGET).shield_ms > 0, "raised");
        fight.tick(&[(STRIKER, RIGHT), (TARGET, RIGHT)]);
        let target = fight.player(TARGET);
        assert_eq!(target.health, MAX_HEALTH, "a hook hurts not");
        if combat == CombatStyle::Classic {
            assert!(target.shield_ms > 0);
            continue;
        }
        assert!(target.fencing.hooked());
        assert_eq!(target.shield_ms, 0, "pulled aside");
        // Still held, it stays down: the mate's blow lands
        fight.place();
        fight.tick(&[(MATE, LEFT), (TARGET, RIGHT)]);
        assert_eq!(fight.player(TARGET).shield_ms, 0);
        assert_eq!(fight.health(TARGET), MAX_HEALTH - sword());
        // A second later than the hook's 1.5 s, it is up again
        fight.ticks(30, &[(TARGET, RIGHT)]);
        assert!(fight.player(TARGET).shield_ms > 0);
    }
}

#[test]
fn a_daggers_blow_in_the_back_does_twice_the_damage_but_not_under_the_classic_rules() {
    let dagger = ItemId::Dagger.attack_damage();
    assert!(dagger > 1 && dagger < ItemId::StoneSword.attack_damage());
    for (combat, turned, dealt) in [
        (CombatStyle::Crossed, false, dagger),
        (CombatStyle::Crossed, true, 2 * dagger),
        (CombatStyle::Classic, true, dagger),
    ] {
        let mut fight = Fight::new(
            combat,
            [
                (STRIKER, ItemId::Dagger),
                (TARGET, ItemId::Stick),
                (MATE, ItemId::Stick),
            ],
        );
        fight.turned = turned;
        fight.tick(&[]);
        fight.tick(&[(STRIKER, LEFT)]);
        assert_eq!(
            MAX_HEALTH - fight.health(TARGET),
            dealt,
            "{combat:?}, turned {turned}"
        );
    }
}

#[test]
fn a_dagger_held_then_let_go_is_thrown_and_falls_back_as_itself() {
    let mut fight = Fight::new(
        CombatStyle::Crossed,
        [
            (STRIKER, ItemId::Dagger),
            (TARGET, ItemId::Stick),
            (MATE, ItemId::Stick),
        ],
    );
    held_blow(&mut fight, 14, &[]);
    assert!(
        fight.player(STRIKER).inventory.inner.get(&0).is_none(),
        "out of the hand"
    );
    let mut hit = false;
    for _ in 0..10 {
        hit |= fight.health(TARGET) < MAX_HEALTH;
        fight.place();
        fight.tick(&[]);
    }
    assert!(hit);
    let thrown = Blow::Throw.factor() * ItemId::Dagger.attack_damage() as f32;
    assert_eq!(fight.health(TARGET), MAX_HEALTH - thrown.round() as u32);
    let world_map = fight.app.world().resource::<ServerWorldMap>();
    let dropped: Vec<ItemId> = world_map
        .dropped_items
        .to_saved()
        .iter()
        .map(|item| item.stack.item_id)
        .collect();
    assert_eq!(dropped, [ItemId::Dagger]);
}

#[test]
fn a_mace_keeps_its_feet_through_its_swing_but_not_after_it() {
    let mut fight = Fight::new(
        CombatStyle::Crossed,
        [
            (STRIKER, ItemId::Stick),
            (TARGET, ItemId::Mace),
            (MATE, ItemId::IronSword),
        ],
    );
    // The mate strikes the target in the tick the target's mace strikes the striker
    fight.tick(&[(TARGET, LEFT), (MATE, LEFT)]);
    assert!(fight.health(STRIKER) < MAX_HEALTH, "the mace landed");
    let target = fight.player(TARGET);
    assert_eq!(target.health, MAX_HEALTH - sword(), "hurt all the same");
    assert_eq!(target.fencing.hitstun_ms, 0, "not stunned");
    assert!(!target.fencing.thrown, "not thrown");
    // Half a second after its blow, a blow stuns it
    fight.ticks(10, &[]);
    fight.place();
    fight.tick(&[(MATE, LEFT)]);
    let target = fight.player(TARGET);
    assert!(target.health < MAX_HEALTH - sword());
    assert!(target.fencing.hitstun_ms > 0);
}

#[test]
fn a_maces_held_blow_shakes_the_players_within_3_blocks() {
    let mut fight = Fight::new(
        CombatStyle::Crossed,
        [
            (STRIKER, ItemId::Mace),
            (TARGET, ItemId::Stick),
            (MATE, ItemId::Stick),
        ],
    );
    // As `held_blow`, the mate 4 blocks east of the striker
    fight.player_mut(TARGET).position = standing(0.5, -12.5);
    fight.ticks(29, &[(STRIKER, LEFT)]);
    fight.place();
    fight.player_mut(MATE).position = standing(4.5, 0.5);
    fight.tick(&[]);
    let quake = Blow::Quake.factor() * ItemId::Mace.attack_damage() as f32;
    assert_eq!(fight.health(TARGET), MAX_HEALTH - quake.round() as u32);
    assert!(fight.player(TARGET).fencing.thrown);
    assert_eq!(fight.health(MATE), MAX_HEALTH, "out of reach");
}

#[test]
fn a_swords_blow_sweeps_the_player_beside_its_target_but_not_under_the_classic_rules() {
    for combat in [CombatStyle::Crossed, CombatStyle::Classic] {
        let mut fight = Fight::new(
            combat,
            [
                (STRIKER, ItemId::IronSword),
                (TARGET, ItemId::Stick),
                (MATE, ItemId::Stick),
            ],
        );
        // The mate beside the target, a block and a half from it
        fight.player_mut(MATE).position = standing(2.0, -1.5);
        fight.tick(&[]);
        fight.tick(&[(STRIKER, LEFT)]);
        assert_eq!(fight.health(TARGET), MAX_HEALTH - sword());
        let swept = match combat {
            CombatStyle::Crossed => melee::sweep_damage(sword()),
            CombatStyle::Classic => 0,
        };
        assert_eq!(fight.health(MATE), MAX_HEALTH - swept, "{combat:?}");
    }
}

#[test]
fn the_long_guard_of_a_spear_pushes_the_striker_back() {
    for (guard, pushed) in [(ItemId::Spear, true), (ItemId::IronSword, false)] {
        let mut fight = Fight::new(
            CombatStyle::Crossed,
            [
                (STRIKER, ItemId::IronSword),
                (TARGET, guard),
                (MATE, ItemId::Stick),
            ],
        );
        fight.ticks(6, &[(TARGET, RIGHT)]);
        fight.tick(&[(STRIKER, LEFT), (TARGET, RIGHT)]);
        assert!(fight.health(TARGET) > MAX_HEALTH - sword(), "guarded");
        // South, away from the target
        let back = fight.player(STRIKER).velocity.z;
        assert_eq!(back > 1.0, pushed, "{guard:?}: {back}");
    }
}

#[test]
fn a_team_mates_blow_lands_during_the_hitstun_and_a_chain_scales_down() {
    let mut fight = Fight::new(
        CombatStyle::Crossed,
        [
            (STRIKER, ItemId::IronSword),
            (TARGET, ItemId::Stick),
            (MATE, ItemId::IronSword),
        ],
    );
    fight.tick(&[(STRIKER, LEFT)]);
    assert_eq!(fight.health(TARGET), MAX_HEALTH - sword());
    assert!(fight.player(TARGET).fencing.hitstun_ms > 0);
    // The next tick, still stunned: the mate's blow lands, at 85 %
    fight.place();
    fight.tick(&[(MATE, LEFT)]);
    let second = fencing::chained_damage(sword(), 1);
    assert!(second < sword());
    assert_eq!(fight.health(TARGET), MAX_HEALTH - sword() - second);
    // Back on its feet and out of the stun, a new chain: the whole blow
    fight.ticks(20, &[]);
    assert_eq!(fight.player(TARGET).chain_hits, 0);
    let before = fight.health(TARGET);
    fight.place();
    fight.tick(&[(STRIKER, LEFT)]);
    assert_eq!(fight.health(TARGET), before - sword());
}

#[test]
fn under_the_classic_rules_a_hit_leaves_its_target_untouchable_and_an_axe_knocks_a_shield_down() {
    let mut fight = Fight::new(
        CombatStyle::Classic,
        [
            (STRIKER, ItemId::IronSword),
            (TARGET, ItemId::Stick),
            (MATE, ItemId::IronAxe),
        ],
    );
    fight.tick(&[(STRIKER, LEFT)]);
    assert_eq!(fight.health(TARGET), MAX_HEALTH - sword());
    assert_eq!(fight.player(TARGET).fencing.hitstun_ms, 0);
    fight.place();
    fight.tick(&[(MATE, LEFT)]);
    assert_eq!(fight.health(TARGET), MAX_HEALTH - sword(), "untouchable");
    // The axe pressed again 600 ms after its swing: a hurried blow
    fight.ticks(11, &[]);
    fight.place();
    fight.tick(&[(MATE, LEFT)]);
    let hurried = melee::blow_damage(ItemId::IronAxe.attack_damage(), 0.6, false);
    assert!(hurried < ItemId::IronAxe.attack_damage());
    assert_eq!(fight.health(TARGET), MAX_HEALTH - sword() - hurried);

    // A shield raised for a quarter of a second, an axe knocks it down for 5 s
    let mut fight = Fight::new(
        CombatStyle::Classic,
        [
            (STRIKER, ItemId::IronAxe),
            (TARGET, ItemId::IronSword),
            (MATE, ItemId::Stick),
        ],
    );
    fight
        .player_mut(TARGET)
        .inventory
        .inner
        .insert(OFFHAND_SLOT, stack(ItemId::Shield));
    fight.ticks(6, &[(TARGET, RIGHT)]);
    fight.tick(&[(STRIKER, LEFT), (TARGET, RIGHT)]);
    assert_eq!(fight.health(TARGET), MAX_HEALTH);
    let target = fight.player(TARGET);
    assert!(target.shield_disabled_ms > 0, "knocked down");
    assert_eq!(target.fencing.posture, fencing::MAX_POSTURE);
}

#[test]
fn a_player_thrown_into_a_wall_splats_stays_down_and_takes_a_riposte() {
    let mut fight = Fight::new(
        CombatStyle::Crossed,
        [
            (STRIKER, ItemId::Mace),
            (TARGET, ItemId::Stick),
            (MATE, ItemId::IronSword),
        ],
    );
    // A wall just behind the target: a mace throws at 11 blocks/s
    fight.wall(-3);
    fight.tick(&[(STRIKER, LEFT)]);
    assert!(fight.health(TARGET) < MAX_HEALTH);
    assert!(fight.player(TARGET).fencing.thrown);
    fight.ticks(2, &[]);
    let target = fight.player(TARGET);
    assert!(target.fencing.splat_ms > 0, "splatted");
    assert!(target.fencing.riposte_ms > 0);
    assert!(!target.fencing.thrown);
    assert_eq!(target.thrower, Some(STRIKER));
    // Down, it does not move, even pressing to
    let at = target.position;
    fight.ticks(2, &[(TARGET, &[NetworkAction::MoveBackward])]);
    let target = fight.player(TARGET);
    assert!(target.position.with_y(0.0).distance(at.with_y(0.0)) < 1e-3);
    // Back on its feet, out of the stun of the blow, the mate's blow is a riposte
    fight.ticks(4, &[]);
    assert_eq!(fight.player(TARGET).chain_hits, 0);
    let before = fight.health(TARGET);
    fight.tick(&[(MATE, LEFT)]);
    let riposte = (sword() as f32 * fencing::RIPOSTE_FACTOR).round() as u32;
    assert_eq!(fight.health(TARGET), before - riposte);

    // Under the classic rules the same blow only throws it against the wall
    let mut fight = Fight::new(
        CombatStyle::Classic,
        [
            (STRIKER, ItemId::Mace),
            (TARGET, ItemId::Stick),
            (MATE, ItemId::IronSword),
        ],
    );
    fight.wall(-3);
    fight.tick(&[(STRIKER, LEFT)]);
    fight.ticks(3, &[]);
    let target = fight.player(TARGET);
    assert!(target.health < MAX_HEALTH);
    assert!(!target.fencing.thrown);
    assert_eq!(target.fencing.splat_ms, 0);
}

#[test]
fn a_thrown_player_techs_its_landing_up_at_once_and_untouchable_a_moment() {
    let mut fight = Fight::new(
        CombatStyle::Crossed,
        [
            (STRIKER, ItemId::IronSword),
            (TARGET, ItemId::Stick),
            (MATE, ItemId::IronSword),
        ],
    );
    fight.tick(&[(STRIKER, LEFT)]);
    assert_eq!(fight.health(TARGET), MAX_HEALTH - sword());
    assert!(fight.player(TARGET).fencing.thrown);
    // In the air, the roll key pressed 150 ms or so before it lands
    fight.ticks(2, &[]);
    assert!(!fight.player(TARGET).on_ground);
    fight.tick(&[(TARGET, &[NetworkAction::SlideOrRoll])]);
    let mut landed = false;
    for _ in 0..6 {
        fight.tick(&[]);
        if fight.player(TARGET).on_ground {
            landed = true;
            break;
        }
    }
    assert!(landed);
    let target = fight.player(TARGET);
    assert!(target.footwork.roll_ms > 0, "up in a roll");
    assert!(target.fencing.untouchable_ms > 0);
    assert!(!target.fencing.thrown && !target.fencing.stunned());
    assert_eq!(target.chain_hits, 0, "the chain ends");
    // Untouchable: the mate's blow swings for nothing
    fight.place();
    fight.tick(&[(MATE, LEFT)]);
    assert_eq!(fight.health(TARGET), MAX_HEALTH - sword());
    // A moment later, a new chain: the whole blow
    fight.ticks(4, &[]);
    fight.place();
    fight.tick(&[(STRIKER, LEFT)]);
    assert_eq!(fight.health(TARGET), MAX_HEALTH - 2 * sword());
}

const SLIDE: &[NetworkAction] = &[NetworkAction::SlideOrRoll];
const PLUNGE: &[NetworkAction] = &[NetworkAction::SneakOrFlyDown, NetworkAction::LeftClick];

#[test]
fn a_plunge_shakes_the_players_within_its_radius_and_not_one_farther() {
    for combat in [CombatStyle::Crossed, CombatStyle::Classic] {
        let mut fight = Fight::new(
            combat,
            [
                (STRIKER, ItemId::IronSword),
                (TARGET, ItemId::Stick),
                (MATE, ItemId::Stick),
            ],
        );
        // The target 2 blocks from where the striker lands, the mate 4
        fight.player_mut(MATE).position = standing(4.5, 0.5);
        let striker = fight.player_mut(STRIKER);
        striker.position.y += 5.0;
        striker.on_ground = false;
        fight.tick(&[(STRIKER, PLUNGE)]);
        let mut dived = fight.player(STRIKER).fencing.plunging;
        // Fallen, five blocks take 12 ticks
        for _ in 0..20 {
            if fight.player(STRIKER).on_ground {
                break;
            }
            fight.tick(&[]);
            dived |= fight.player(STRIKER).fencing.plunging;
        }
        assert!(fight.player(STRIKER).on_ground);
        assert_eq!(fight.health(MATE), MAX_HEALTH, "out of reach");
        if combat == CombatStyle::Classic {
            assert!(!dived);
            assert_eq!(fight.health(TARGET), MAX_HEALTH);
            continue;
        }
        assert!(dived);
        assert!(fight.player(STRIKER).fencing.recovery_ms > 0);
        // 7 with an iron sword, stunned, and thrown up and away
        let target = fight.player(TARGET);
        assert_eq!(target.health, MAX_HEALTH - 7);
        assert!(target.fencing.hitstun_ms > 0);
        assert!(target.fencing.thrown);
    }
}

#[test]
fn a_dodge_makes_a_blow_swing_for_nothing_but_not_under_the_classic_rules() {
    for combat in [CombatStyle::Crossed, CombatStyle::Classic] {
        let mut fight = Fight::new(
            combat,
            [
                (STRIKER, ItemId::IronSword),
                (TARGET, ItemId::IronSword),
                (MATE, ItemId::Stick),
            ],
        );
        // The target dodges in the tick the blow comes
        fight.tick(&[(STRIKER, LEFT), (TARGET, SLIDE)]);
        if combat == CombatStyle::Classic {
            assert_eq!(fight.health(TARGET), MAX_HEALTH - sword());
            assert_eq!(fight.player(TARGET).fencing.dodges, 0);
            continue;
        }
        assert_eq!(fight.health(TARGET), MAX_HEALTH, "dodged");
        let target = fight.player(TARGET);
        assert_eq!(target.fencing.dodges, 1);
        // Away from the striker, back from where it looks
        assert!(target.position.z < home(TARGET).z - 1.0);
        // The dodge over and the sword recharged, the next blow lands
        fight.ticks(10, &[]);
        fight.place();
        fight.tick(&[(STRIKER, LEFT)]);
        assert_eq!(fight.health(TARGET), MAX_HEALTH - sword());
    }
}

#[test]
fn a_blow_struck_running_at_the_target_hits_harder_but_not_under_the_classic_rules() {
    for combat in [CombatStyle::Crossed, CombatStyle::Classic] {
        let mut fight = Fight::new(
            combat,
            [
                (STRIKER, ItemId::IronSword),
                (TARGET, ItemId::Stick),
                (MATE, ItemId::Stick),
            ],
        );
        // Three blocks south of the target, thrown at it at 16 blocks/s, then striking
        let striker = fight.player_mut(STRIKER);
        striker.position = standing(0.5, 1.5);
        striker.velocity = Vec3::new(0.0, 0.0, -16.0);
        fight.tick(&[]);
        fight.tick(&[(STRIKER, LEFT)]);
        let dealt = MAX_HEALTH - fight.health(TARGET);
        if combat == CombatStyle::Classic {
            assert_eq!(dealt, sword());
            continue;
        }
        // About a quarter more
        assert!(dealt > sword() && dealt <= 8, "{dealt}");
    }
}
