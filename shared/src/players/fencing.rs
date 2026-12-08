//! The duel's language under crossing blades (`CombatStyle::Crossed`, `docs/design/combat.md`,
//! C1 to C5): the cadence of the blows, the held blow, the guard and its perfect parry, the
//! posture, and the stun of a blow taken.
//!
//! - **Cadence.** A blow waits for the recharge of its weapon, as under the classic rules, but a
//!   press before the recharge is full is kept `BUFFER_MS` and struck at once when it is: there
//!   are no hurried blows. A blow struck within `GOLDEN_MS` of the end of the recharge chains:
//!   light, light, then a **finisher**, which strikes `WINDUP_MS` after its press (the others see
//!   it coming), throws back further and makes the next blow wait `RECOVERY_MS` more. A blow in
//!   the air is an **aerial** one (`AERIAL_FACTOR`) once the striker has been off the ground for
//!   `AERIAL_AFTER_MS`.
//! - **Held blow.** The button held `HOLD_MS` after its press charges the held blow of the weapon
//!   (`WeaponClass::held_blow`; the sword's lunge, a dash and a heavy blow), let go after
//!   `CHARGED_MS` of charge to strike it. Raising the guard while charging is a **feint**: the
//!   charge is dropped, for `FEINT_POSTURE`.
//! - **Guard.** The right button with a melee weapon and no shield raises a frontal guard at once,
//!   which slows the walk to `GUARD_SPEED`. Raised `PERFECT_MS` or less before a blow, it parries
//!   it perfectly.
//! - **Posture.** `MAX_POSTURE` points, drained by the blows a guard stops and given back
//!   `POSTURE_REGEN` a second once out of guard for `REGEN_AFTER_MS`; at 0 the guard breaks.
//! - **Stun.** A stagger (a blow perfectly parried, a guard broken) and the hitstun of a blow
//!   taken from a player stop the blows, the guard and the dodge, and weaken the walk.
//! - **Throw.** A blow that hurts adds its push to the velocity of its target
//!   (`Player::throw`), bent by the way the target holds (`influenced`), and the target is
//!   **thrown** until it stands again. Thrown, the slide and roll key pressed less than `TECH_MS`
//!   before landing **techs**: up in a roll at once, untouchable `TECH_MS`. Thrown into a wall
//!   faster than `SPLAT_SPEED`, it **splats**: down `SPLAT_MS`, and its next hit taken is a
//!   riposte.
//!
//! The state (`Fencing`) steps with each input (`step_player`), in the movement the client
//! predicts and replays (it is part of the `MovementState`) as the server does; the server
//! changes it when a blow lands (`Fencing::drain`, `stagger`, `stun`).

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

use super::melee::WeaponClass;
use super::movement::MAX_FRAME_DELTA_MS;
use super::Player;
use crate::messages::{NetworkAction, PlayerFrameInput};
use crate::world::{ChunkMap, CombatStyle, ItemId};

/// How long before the end of the recharge a press is kept, to strike once it is full, in ms.
pub const BUFFER_MS: u32 = 150;
/// How long after the end of the recharge a blow still chains, in ms: the golden window.
pub const GOLDEN_MS: u32 = 250;
/// How long a finisher winds up between its press and its blow, in ms.
pub const WINDUP_MS: u32 = 120;
/// How much longer the blow after a finisher waits, in ms.
pub const RECOVERY_MS: u32 = 200;
/// How long a striker must have been off the ground for its blow to be an aerial one, in ms.
pub const AERIAL_AFTER_MS: u32 = 250;
/// What an aerial blow multiplies the damage by.
pub const AERIAL_FACTOR: f32 = 1.25;
/// How long the button stays down after its press before the held blow charges, in ms.
pub const HOLD_MS: u32 = 170;
/// How long the held blow charges before it strikes when the button is let go, in ms.
pub const CHARGED_MS: u32 = 350;
/// What a feint costs of posture.
pub const FEINT_POSTURE: f32 = 15.0;
/// How long a lunge dashes before its blow, in ms: 3 blocks at `LUNGE_SPEED`.
pub const LUNGE_MS: u32 = 120;
/// How fast a lunge dashes, in blocks/s (the Dash Bracer's speed, `constants::DASH_SPEED`).
pub const LUNGE_SPEED: f32 = super::constants::DASH_SPEED;
/// A guard raised this long or less before a blow parries it perfectly, in ms.
pub const PERFECT_MS: u32 = 170;
/// The speed of a player against its walk while its guard is up.
pub const GUARD_SPEED: f32 = 0.35;
/// The speed of a staggered player against its walk, and of one in hitstun.
pub const STAGGER_SPEED: f32 = 0.5;
pub const HITSTUN_SPEED: f32 = 0.3;
/// How long a striker parried perfectly staggers, and takes ripostes, in ms.
pub const PARRIED_STAGGER_MS: u32 = 600;
pub const PARRIED_RIPOSTE_MS: u32 = 1100;
/// What a riposte multiplies the damage by.
pub const RIPOSTE_FACTOR: f32 = 1.5;
/// The posture of a player, full.
pub const MAX_POSTURE: f32 = 100.0;
/// How fast the posture comes back, in points a second, once out of guard for
/// `REGEN_AFTER_MS`.
pub const POSTURE_REGEN: f32 = 28.0;
pub const REGEN_AFTER_MS: u32 = 900;
/// A guard broken: how long its player staggers, how long it takes ripostes, in ms, and the
/// posture it is given back.
pub const BROKEN_STAGGER_MS: u32 = 950;
pub const BROKEN_RIPOSTE_MS: u32 = 1300;
pub const BROKEN_POSTURE: f32 = 55.0;
/// What an axe multiplies the posture its blows drain by, and a shield the posture it takes.
pub const AXE_POSTURE: f32 = 1.6;
pub const SHIELD_POSTURE: f32 = 0.5;
/// What the posture a creature's blow drains, and a heavy one (a Roller's charge, the Ember
/// Mother's blow).
pub const CREATURE_POSTURE: f32 = 18.0;
pub const HEAVY_CREATURE_POSTURE: f32 = 40.0;
/// What each hit already taken in a chain multiplies the damage of the next by.
pub const CHAIN_SCALING: f32 = 0.85;
/// How much the way a thrown player holds bends its throw: along it, `1 + INFLUENCE` as far;
/// against it, `1 - INFLUENCE`.
pub const INFLUENCE: f32 = 0.2;
/// The fastest a throw leaves its target going across, in blocks/s, however many blows add up.
pub const MOST_THROW_SPEED: f32 = 16.0;
/// How long before a landing a press of the slide and roll key techs it, in ms, and how long
/// the player who techs is then untouchable.
pub const TECH_MS: u32 = 220;
/// How fast a thrown player must go into a wall to splat against it, in blocks/s.
pub const SPLAT_SPEED: f32 = 6.5;
/// How long a player splatted against a wall stays down, and takes ripostes, in ms.
pub const SPLAT_MS: u32 = 650;
pub const SPLAT_RIPOSTE_MS: u32 = 1100;
/// The longest the rest since the last blow and a raised guard are counted, in ms.
const MOST_MS: u16 = u16::MAX;

/// A blow of the duel.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blow {
    /// A tap, alone or the first two of a chain.
    Light,
    /// The third blow of a chain.
    Finisher,
    /// The sword's held blow: a dash, then a heavy blow.
    Lunge,
}

impl Blow {
    /// What the blow multiplies the damage by.
    pub fn factor(self) -> f32 {
        match self {
            Self::Light | Self::Finisher => 1.0,
            Self::Lunge => 1.35,
        }
    }

    /// The posture the blow drains from the guard that stops it.
    pub fn posture(self) -> f32 {
        match self {
            Self::Light => 18.0,
            Self::Finisher => 30.0,
            Self::Lunge => 65.0,
        }
    }

    /// How long the player it hurts is stunned, in ms.
    pub fn hitstun_ms(self) -> u32 {
        match self {
            Self::Light => 230,
            Self::Finisher => 520,
            Self::Lunge => 480,
        }
    }

    /// What the blow multiplies the throw back by, and the least upward speed it throws at, in
    /// blocks/s (none: the small hop of every throw back).
    pub fn knock_back(self) -> (f32, Option<f32>) {
        match self {
            Self::Light => (1.0, None),
            Self::Finisher => (2.0, Some(6.5)),
            // 8 blocks/s against the 5 of a blow
            Self::Lunge => (1.6, None),
        }
    }
}

/// A blow struck: what it is, and whether it is an aerial one.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swing {
    pub blow: Blow,
    pub aerial: bool,
}

impl Swing {
    /// The damage of the swing for a weapon of `base` points; never nothing.
    pub fn damage(self, base: u32) -> u32 {
        let aerial = if self.aerial { AERIAL_FACTOR } else { 1.0 };
        ((base as f32 * self.blow.factor() * aerial).round() as u32).max(1)
    }
}

/// What the hands of a player do in an input, for its fencing (`Fencing::step`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hands {
    /// The item held.
    pub held: Option<ItemId>,
    /// Whether the left button is down.
    pub attack: bool,
    /// Whether the right button asks for the guard: down with a melee weapon, no shield to
    /// raise.
    pub guard: bool,
    /// Whether a shield is up.
    pub shield: bool,
    /// Whether the player aims at a bed, which its blade breaks: the button held breaks it, and
    /// charges nothing.
    pub breaks: bool,
    pub on_ground: bool,
    pub falling: bool,
    pub flies_or_swims: bool,
    pub delta_ms: u64,
}

impl Hands {
    /// The hands of `player` in `action`.
    pub fn of(player: &Player, action: &PlayerFrameInput, world: &ChunkMap) -> Self {
        let held = super::blocks::held_item(player, action);
        let attack = action.is_pressed(NetworkAction::LeftClick);
        let guard = action.is_pressed(NetworkAction::RightClick)
            && !action.is_pressed(NetworkAction::LowerBow)
            && WeaponClass::of(held).guards()
            && held.is_none_or(|held| super::bow::full_draw_ms(held).is_none())
            && player.riding.is_none()
            && super::shield::shield_slot(player, action.hotbar_slot).is_none();
        let breaks = attack
            && WeaponClass::of(held).held_blow().is_some()
            && super::blocks::aims_at_bed(player, world, action);
        Self {
            held,
            attack,
            guard,
            shield: player.shield_ms > 0,
            breaks,
            on_ground: player.on_ground,
            falling: player.gravity.to_local(player.velocity).y < 0.0,
            flies_or_swims: player.is_flying || player.is_swimming,
            delta_ms: action.delta_ms,
        }
    }
}

/// What an input made of the fencing of a player.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stepped {
    /// The blow struck in this input.
    pub swing: Option<Swing>,
    /// Whether a lunge started in this input: its dash starts.
    pub lunges: bool,
    /// Whether the guard raised in this input dropped a charge.
    pub feinted: bool,
}

/// The fencing of a player (see the module): part of the `MovementState`, so that the client
/// predicts it, and the others see the guard, the charge and the wind-up. Not saved.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Fencing {
    /// The item held at the last input; `None` before the first.
    weapon: Option<Option<ItemId>>,
    /// The ms since the last blow, and the ms its weapon recharges for.
    rest_ms: u16,
    recharge_ms: u16,
    /// The blows of the chain under way, the last included: a third chained is a finisher.
    chain: u8,
    /// Whether the left button was down in the last input, and how long since its press.
    down: bool,
    held_ms: u16,
    /// How long the held blow has charged, in ms: 0 while it does not.
    charge_ms: u16,
    /// Whether the charge was dropped (a feint), until the button is let go.
    dropped: bool,
    /// A blow pressed before the end of the recharge, struck once it is full.
    buffered: Option<Blow>,
    /// A blow under way: a finisher winding up or a lunge dashing, and the ms before it strikes.
    pending: Option<(Blow, u16)>,
    /// How long the guard has been up, in ms; 0 while it is down.
    pub guard_ms: u16,
    /// The posture left, from 0 to `MAX_POSTURE`.
    pub posture: f32,
    /// How long the guard and the shield have been down, in ms.
    out_of_guard_ms: u16,
    /// What is left of a stagger, of a hitstun, and of the time the player takes ripostes, in
    /// ms.
    pub stagger_ms: u16,
    pub hitstun_ms: u16,
    pub riposte_ms: u16,
    /// How long the player has been off the ground, in ms.
    air_ms: u16,
    /// How many blows the player struck, wrapping: the others hear and see each one.
    pub blows: u8,
    /// Whether the player was thrown by a blow (`Player::throw`) and does not stand again yet:
    /// on the ground no faster than `SPLAT_SPEED`.
    pub thrown: bool,
    /// What is left of the last press of the slide and roll key while thrown, in ms: a landing
    /// meanwhile techs (`TECH_MS`).
    tech_ms: u16,
    /// What is left of the moment untouchable after a tech, and of a splat, in ms.
    pub untouchable_ms: u16,
    pub splat_ms: u16,
}

impl Default for Fencing {
    /// Rested, the posture full.
    fn default() -> Self {
        Self {
            weapon: None,
            rest_ms: MOST_MS,
            recharge_ms: 0,
            chain: 0,
            down: false,
            held_ms: 0,
            charge_ms: 0,
            dropped: false,
            buffered: None,
            pending: None,
            guard_ms: 0,
            posture: MAX_POSTURE,
            out_of_guard_ms: MOST_MS,
            stagger_ms: 0,
            hitstun_ms: 0,
            riposte_ms: 0,
            air_ms: 0,
            blows: 0,
            thrown: false,
            tech_ms: 0,
            untouchable_ms: 0,
            splat_ms: 0,
        }
    }
}

fn add(ms: u16, delta: u16) -> u16 {
    ms.saturating_add(delta)
}

impl Fencing {
    /// Whether the player is staggered, in hitstun or splatted: no blow, no guard, no dodge.
    pub fn stunned(&self) -> bool {
        self.stagger_ms > 0 || self.hitstun_ms > 0 || self.splat_ms > 0
    }

    /// A press of the slide and roll key: thrown, it techs a landing within `TECH_MS`.
    pub fn press_tech(&mut self) {
        if self.thrown {
            self.tech_ms = TECH_MS as u16;
        }
    }

    /// Whether a landing now techs: thrown, the slide and roll key pressed less than `TECH_MS`
    /// before. A tech ends the throw and the hitstun, and the player is untouchable `TECH_MS`.
    pub fn tech(&mut self) -> bool {
        if !self.thrown || self.tech_ms == 0 {
            return false;
        }
        self.thrown = false;
        self.tech_ms = 0;
        self.hitstun_ms = 0;
        self.untouchable_ms = TECH_MS as u16;
        true
    }

    /// The thrown player hits a wall: down `SPLAT_MS`, taking ripostes `SPLAT_RIPOSTE_MS`.
    pub fn splat(&mut self) {
        self.thrown = false;
        self.tech_ms = 0;
        self.splat_ms = SPLAT_MS as u16;
        self.riposte_ms = self.riposte_ms.max(SPLAT_RIPOSTE_MS as u16);
        self.drop_blows();
    }

    /// Whether the held blow is charging, which glows.
    pub fn charging(&self) -> bool {
        self.charge_ms > 0
    }

    /// Whether the held blow is charged: let go, it strikes.
    pub fn charged(&self) -> bool {
        u32::from(self.charge_ms) >= CHARGED_MS
    }

    /// Whether a finisher winds up, which the others see coming.
    pub fn winding_up(&self) -> bool {
        matches!(self.pending, Some((Blow::Finisher, _)))
    }

    /// Whether a lunge dashes.
    pub fn lunging(&self) -> bool {
        matches!(self.pending, Some((Blow::Lunge, _)))
    }

    /// How far the next blow with `held` is recharged, from 0 to 1.
    pub fn recharge(&self, held: Option<ItemId>) -> f32 {
        if self.weapon.is_some_and(|weapon| weapon != held) {
            return 0.0;
        }
        if self.recharge_ms == 0 {
            return 1.0;
        }
        (f32::from(self.rest_ms) / f32::from(self.recharge_ms)).min(1.0)
    }

    /// What is left of the golden window, from 1 as it opens to 0 as it closes; none outside
    /// of it, before any blow, or while a blow is under way.
    pub fn golden(&self, held: Option<ItemId>) -> Option<f32> {
        if self.recharge(held) < 1.0
            || self.rest_ms == MOST_MS
            || self.recharge_ms == 0
            || self.pending.is_some()
        {
            return None;
        }
        let past = u32::from(self.rest_ms) - u32::from(self.recharge_ms);
        (past <= GOLDEN_MS).then(|| 1.0 - past as f32 / GOLDEN_MS as f32)
    }

    /// Whether a blow may strike in the next input although its button is up: one kept, wound
    /// up, dashing, or charged and let go.
    pub fn may_strike(&self) -> bool {
        self.down || self.pending.is_some() || self.buffered.is_some()
    }

    /// Whether the left button, down, should be let go to be pressed again in time for the
    /// next blow: the recharge is within `BUFFER_MS` of its end. For a hand that clicks, as the
    /// bots do, holding no longer strikes again under crossing blades.
    pub fn wants_release(&self) -> bool {
        self.down
            && self.pending.is_none()
            && u32::from(self.recharge_ms).saturating_sub(u32::from(self.rest_ms)) <= BUFFER_MS
    }

    /// Takes `posture` from the guard that stopped a blow. At 0 the guard breaks: the player
    /// staggers, takes ripostes, and is given back `BROKEN_POSTURE`. Returns whether it broke.
    pub fn drain(&mut self, posture: f32) -> bool {
        self.posture = (self.posture - posture).max(0.0);
        self.out_of_guard_ms = 0;
        if self.posture > 0.0 {
            return false;
        }
        self.posture = BROKEN_POSTURE;
        self.guard_ms = 0;
        self.stagger(BROKEN_STAGGER_MS, BROKEN_RIPOSTE_MS);
        true
    }

    /// Staggers the player for `ms`, and lets it take ripostes for `riposte_ms`.
    pub fn stagger(&mut self, ms: u32, riposte_ms: u32) {
        self.stagger_ms = self.stagger_ms.max(ms.min(u32::from(MOST_MS)) as u16);
        self.riposte_ms = self
            .riposte_ms
            .max(riposte_ms.min(u32::from(MOST_MS)) as u16);
        self.drop_blows();
    }

    /// Stuns the player hit by a blow for `ms`.
    pub fn stun(&mut self, ms: u32) {
        self.hitstun_ms = self.hitstun_ms.max(ms.min(u32::from(MOST_MS)) as u16);
        self.drop_blows();
    }

    /// Whether the blow the player takes now is a riposte, which uses the window up.
    pub fn take_riposte(&mut self) -> bool {
        let riposte = self.riposte_ms > 0;
        self.riposte_ms = 0;
        riposte
    }

    /// Drops the blow under way, the one kept and the charge.
    fn drop_blows(&mut self) {
        self.pending = None;
        self.buffered = None;
        self.charge_ms = 0;
        self.dropped = self.down;
        self.guard_ms = 0;
    }

    /// Strikes `blow` now with a weapon of `class`.
    fn strike(&mut self, blow: Blow, class: WeaponClass, hands: &Hands) -> Swing {
        self.rest_ms = 0;
        let recovery = if blow == Blow::Finisher {
            RECOVERY_MS
        } else {
            0
        };
        self.recharge_ms = (class.recharge_ms() + recovery) as u16;
        self.blows = self.blows.wrapping_add(1);
        Swing {
            blow,
            aerial: !hands.on_ground
                && hands.falling
                && !hands.flies_or_swims
                && u32::from(self.air_ms) >= AERIAL_AFTER_MS,
        }
    }

    /// A tap struck now: light, or the finisher of a chain, which winds up first.
    fn tap(&mut self, class: WeaponClass, hands: &Hands) -> Option<Swing> {
        let chained = u32::from(self.rest_ms) <= u32::from(self.recharge_ms) + GOLDEN_MS;
        let step = if chained { self.chain + 1 } else { 1 };
        if step >= 3 {
            self.chain = 0;
            self.pending = Some((Blow::Finisher, WINDUP_MS as u16));
            return None;
        }
        self.chain = step;
        Some(self.strike(Blow::Light, class, hands))
    }

    /// Counts the input of `hands` (see the module). Returns what it did.
    pub fn step(&mut self, hands: &Hands) -> Stepped {
        let delta = hands.delta_ms.min(MAX_FRAME_DELTA_MS) as u16;
        let class = WeaponClass::of(hands.held);
        if self.weapon.is_some_and(|weapon| weapon != hands.held) {
            // Another item starts the recharge and the chain again
            self.rest_ms = 0;
            self.recharge_ms = class.recharge_ms() as u16;
            self.chain = 0;
            self.pending = None;
            self.buffered = None;
            self.charge_ms = 0;
        }
        self.weapon = Some(hands.held);
        self.rest_ms = add(self.rest_ms, delta);
        self.stagger_ms = self.stagger_ms.saturating_sub(delta);
        self.hitstun_ms = self.hitstun_ms.saturating_sub(delta);
        self.riposte_ms = self.riposte_ms.saturating_sub(delta);
        self.tech_ms = self.tech_ms.saturating_sub(delta);
        self.untouchable_ms = self.untouchable_ms.saturating_sub(delta);
        self.splat_ms = self.splat_ms.saturating_sub(delta);
        self.air_ms = if hands.on_ground || hands.flies_or_swims {
            0
        } else {
            add(self.air_ms, delta)
        };
        let stunned = self.stunned();
        let mut stepped = Stepped::default();

        // The guard, up at once
        let guards = hands.guard && !stunned && self.pending.is_none();
        self.guard_ms = if guards { add(self.guard_ms, delta) } else { 0 };
        let guarding = self.guard_ms > 0 || hands.shield;
        if guarding && self.charge_ms > 0 {
            self.charge_ms = 0;
            self.dropped = true;
            self.posture = (self.posture - FEINT_POSTURE).max(0.0);
            stepped.feinted = true;
        }
        if guarding {
            self.out_of_guard_ms = 0;
        } else {
            self.out_of_guard_ms = add(self.out_of_guard_ms, delta);
            if u32::from(self.out_of_guard_ms) >= REGEN_AFTER_MS {
                let regen = POSTURE_REGEN * f32::from(delta) / 1000.0;
                self.posture = (self.posture + regen).min(MAX_POSTURE);
            }
        }

        // The left button
        let pressed = hands.attack && !self.down;
        let released = !hands.attack && self.down;
        self.down = hands.attack;
        if pressed {
            self.held_ms = 0;
            self.dropped = false;
        }
        self.held_ms = if hands.attack {
            add(self.held_ms, delta)
        } else {
            0
        };
        let charges = class.held_blow().is_some()
            && hands.attack
            && !hands.breaks
            && !self.dropped
            && !guarding
            && !stunned
            && u32::from(self.held_ms) > HOLD_MS;
        let charged = self.charged();
        self.charge_ms = if charges {
            (u32::from(self.held_ms) - HOLD_MS) as u16
        } else {
            0
        };
        if hands.breaks {
            self.dropped = true;
        }
        if stunned {
            self.drop_blows();
            return stepped;
        }
        if guarding {
            self.buffered = None;
            return stepped;
        }
        if let Some((blow, left)) = self.pending {
            if u32::from(left) > u32::from(delta) {
                self.pending = Some((blow, left - delta));
                return stepped;
            }
            self.pending = None;
            stepped.swing = Some(self.strike(blow, class, hands));
            return stepped;
        }
        let ready = self.rest_ms >= self.recharge_ms;
        let wanted = if released && charged {
            class.held_blow()
        } else if pressed {
            Some(Blow::Light)
        } else {
            None
        };
        if let Some(blow) = wanted {
            let early = u32::from(self.recharge_ms).saturating_sub(u32::from(self.rest_ms));
            // A lunge charged waits for its recharge, whatever it takes
            if !ready && (blow == Blow::Lunge || early <= BUFFER_MS) {
                self.buffered = Some(blow);
            }
        }
        if !ready {
            return stepped;
        }
        let blow = match (wanted, self.buffered.take()) {
            (Some(blow), _) | (None, Some(blow)) => Some(blow),
            // Held, the weapons with no held blow strike again once recharged
            (None, None) => (hands.attack && class.held_blow().is_none()).then_some(Blow::Light),
        };
        match blow {
            Some(Blow::Lunge) => {
                self.chain = 0;
                self.pending = Some((Blow::Lunge, LUNGE_MS as u16));
                stepped.lunges = true;
            }
            Some(_) => stepped.swing = self.tap(class, hands),
            None => {}
        }
        stepped
    }
}

/// Steps the fencing of `player` by `action` under crossing blades (`Fencing::step`), and starts
/// the dash of a lunge. Returns the blow struck. Nothing under the classic rules, nor for a dead
/// player.
pub fn step_player(player: &mut Player, action: &PlayerFrameInput, world: &ChunkMap) -> Stepped {
    if player.combat != CombatStyle::Crossed || player.is_dead() {
        return Stepped::default();
    }
    let hands = Hands::of(player, action, world);
    let stepped = player.fencing.step(&hands);
    if stepped.lunges && !player.is_flying && !player.is_gliding && !player.is_swimming {
        let look = player.gravity.to_local(action.camera.forward().as_vec3());
        let heading = Vec2::new(look.x, look.z)
            .try_normalize()
            .unwrap_or(Vec2::NEG_Y);
        let footwork = &mut player.footwork;
        footwork.bracer_ms = LUNGE_MS;
        footwork.bracer_heading = heading;
        footwork.sliding = false;
    }
    stepped
}

/// How much the fencing of `player` slows its walk: its guard, a stagger or a hitstun; a splat
/// stops it.
pub fn speed_factor(player: &Player) -> f32 {
    let fencing = &player.fencing;
    if fencing.splat_ms > 0 {
        0.0
    } else if fencing.hitstun_ms > 0 {
        HITSTUN_SPEED
    } else if fencing.guard_ms > 0 {
        GUARD_SPEED
    } else if fencing.stagger_ms > 0 {
        STAGGER_SPEED
    } else {
        1.0
    }
}

/// The way a throw along `away` goes, a horizontal unit vector, bent by `held`, the way its
/// target holds (a unit vector, or zero): along it `1 + INFLUENCE` as far, against it
/// `1 - INFLUENCE`, across it a little to that side.
pub fn influenced(away: Vec2, held: Vec2) -> Vec2 {
    away + held * INFLUENCE
}

/// Whether a thrown player stopped by a wall it went into at `into` blocks/s splats.
pub fn splats(into: f32) -> bool {
    into > SPLAT_SPEED
}

/// The damage of a hit taken in a chain after `hits` others.
pub fn chained_damage(damage: u32, hits: u8) -> u32 {
    ((damage as f32 * CHAIN_SCALING.powi(i32::from(hits))).round() as u32).max(1)
}

/// Whether a guard (or a shield) up for `raised_ms` parries a blow perfectly.
pub fn is_perfect(raised_ms: u32) -> bool {
    raised_ms > 0 && raised_ms <= PERFECT_MS
}

/// The posture a blow of `blow` drains from the guard that stops it, an axe's (`breaks_shields`)
/// more, a shield's guard less.
pub fn posture_damage(blow: Blow, axe: bool, shield: bool) -> f32 {
    let axe = if axe { AXE_POSTURE } else { 1.0 };
    let shield = if shield { SHIELD_POSTURE } else { 1.0 };
    blow.posture() * axe * shield
}

#[cfg(test)]
mod tests {
    use super::*;

    const SWORD: Option<ItemId> = Some(ItemId::IronSword);
    const AXE: Option<ItemId> = Some(ItemId::IronAxe);

    fn hands(held: Option<ItemId>, attack: bool, delta_ms: u64) -> Hands {
        Hands {
            held,
            attack,
            on_ground: true,
            delta_ms,
            ..Default::default()
        }
    }

    /// Steps `fencing` for `ms` in inputs of 10 ms, the button down or not; returns the blows
    /// struck, each with the ms it was struck at, counted from the start.
    fn run(fencing: &mut Fencing, held: Option<ItemId>, attack: bool, ms: u32) -> Vec<(u32, Blow)> {
        let mut struck = Vec::new();
        for t in (10..=ms).step_by(10) {
            if let Some(swing) = fencing.step(&hands(held, attack, 10)).swing {
                struck.push((t, swing.blow));
            }
        }
        struck
    }

    /// A click: the button down an input, then up for `then_ms`.
    fn click(fencing: &mut Fencing, held: Option<ItemId>, then_ms: u32) -> Vec<(u32, Blow)> {
        let mut struck = run(fencing, held, true, 10);
        struck.extend(
            run(fencing, held, false, then_ms)
                .into_iter()
                .map(|(t, blow)| (t + 10, blow)),
        );
        struck
    }

    #[test]
    fn a_press_strikes_at_once_and_one_early_waits_for_the_recharge_but_no_longer_than_150_ms() {
        let mut fencing = Fencing::default();
        assert_eq!(click(&mut fencing, SWORD, 390), [(10, Blow::Light)]);
        // 400 ms after the blow, 100 before the end of the recharge: kept, struck at 500
        assert_eq!(click(&mut fencing, SWORD, 200), [(110, Blow::Light)]);
        // 210 ms after it, 290 before the end: dropped, no hurried blow
        assert!(click(&mut fencing, SWORD, 590).is_empty());
        assert_eq!(fencing.recharge(SWORD), 1.0);
    }

    #[test]
    fn blows_in_the_golden_window_chain_light_light_and_a_finisher_that_winds_up() {
        let mut fencing = Fencing::default();
        // A click each 500 ms: each just as the recharge ends
        assert_eq!(click(&mut fencing, SWORD, 490), [(10, Blow::Light)]);
        assert_eq!(click(&mut fencing, SWORD, 490), [(10, Blow::Light)]);
        // The third winds up 120 ms before it strikes
        assert!(run(&mut fencing, SWORD, true, 10).is_empty());
        assert!(fencing.winding_up());
        assert_eq!(fencing.golden(SWORD), None);
        assert_eq!(
            run(&mut fencing, SWORD, false, 120),
            [(120, Blow::Finisher)]
        );
        assert!(!fencing.winding_up());
        assert_eq!(fencing.blows, 3);
        // The next blow waits 200 ms more: not yet at 500 ms
        assert_eq!(fencing.recharge(SWORD), 0.0);
        run(&mut fencing, SWORD, false, 500);
        assert!(fencing.recharge(SWORD) < 1.0);
        run(&mut fencing, SWORD, false, 200);
        assert_eq!(fencing.recharge(SWORD), 1.0);
        // The chain starts again: a light blow
        assert_eq!(click(&mut fencing, SWORD, 10), [(10, Blow::Light)]);
        assert_eq!(fencing.chain, 1);
    }

    #[test]
    fn out_of_the_golden_window_the_chain_starts_again() {
        let mut fencing = Fencing::default();
        click(&mut fencing, SWORD, 490);
        // 770 ms after: 270 past the end of the recharge
        run(&mut fencing, SWORD, false, 270);
        assert_eq!(fencing.golden(SWORD), None);
        assert_eq!(click(&mut fencing, SWORD, 490), [(10, Blow::Light)]);
        assert_eq!(fencing.chain, 1);
        assert_eq!(click(&mut fencing, SWORD, 490), [(10, Blow::Light)]);
        assert_eq!(fencing.chain, 2);
        // Within the window, 230 ms past its start, the third is the finisher
        run(&mut fencing, SWORD, false, 230);
        assert_eq!(
            fencing.golden(SWORD).map(|g| (g * 100.0).round()),
            Some(12.0)
        );
        click(&mut fencing, SWORD, 0);
        assert!(fencing.winding_up());
    }

    #[test]
    fn a_blow_in_the_air_is_aerial_only_after_a_quarter_of_a_second_off_the_ground() {
        let mut fencing = Fencing::default();
        let air = |attack, falling| Hands {
            falling,
            on_ground: false,
            ..hands(AXE, attack, 50)
        };
        for _ in 0..4 {
            fencing.step(&air(false, false));
        }
        let swing = fencing.step(&air(true, true)).swing.unwrap();
        assert!(swing.aerial, "250 ms in the air");
        assert_eq!(swing.damage(8), 10);
        // A hop: struck 100 ms after leaving the ground
        let mut fencing = Fencing::default();
        fencing.step(&air(false, true));
        let swing = fencing.step(&air(true, true)).swing.unwrap();
        assert!(!swing.aerial);
    }

    #[test]
    fn the_button_held_charges_the_lunge_let_go_early_it_strikes_nothing_more() {
        let mut fencing = Fencing::default();
        // The press strikes a light blow, then the hold charges
        assert_eq!(run(&mut fencing, SWORD, true, 170), [(10, Blow::Light)]);
        assert!(!fencing.charging());
        run(&mut fencing, SWORD, true, 20);
        assert!(fencing.charging());
        // Let go 300 ms into the charge: dropped
        run(&mut fencing, SWORD, true, 280);
        assert!(!fencing.charged());
        assert!(run(&mut fencing, SWORD, false, 600).is_empty());
        // Held past 350 ms of charge: let go, it dashes 120 ms and strikes
        run(&mut fencing, SWORD, true, 530);
        assert!(fencing.charged());
        let stepped = fencing.step(&hands(SWORD, false, 10));
        assert!(stepped.lunges && stepped.swing.is_none());
        assert!(fencing.lunging());
        assert_eq!(run(&mut fencing, SWORD, false, 120), [(120, Blow::Lunge)]);
        // A dash of 3 blocks
        assert!((LUNGE_SPEED * LUNGE_MS as f32 / 1000.0 - 3.0).abs() < 1e-3);
    }

    #[test]
    fn weapons_with_no_held_blow_strike_again_while_the_button_is_held() {
        let mut fencing = Fencing::default();
        let struck = run(&mut fencing, AXE, true, 2000);
        let times: Vec<u32> = struck.iter().map(|(t, _)| *t).collect();
        assert_eq!(times, [10, 1010]);
        assert!(!fencing.charging());
    }

    #[test]
    fn the_guard_raised_while_charging_is_a_feint_and_costs_posture() {
        let mut fencing = Fencing::default();
        run(&mut fencing, SWORD, true, 300);
        assert!(fencing.charging());
        let feint = Hands {
            guard: true,
            ..hands(SWORD, true, 10)
        };
        assert!(fencing.step(&feint).feinted);
        assert!(!fencing.charging());
        assert_eq!(fencing.posture, MAX_POSTURE - FEINT_POSTURE);
        // The guard lowered, the button still down: no charge until it is pressed again
        run(&mut fencing, SWORD, true, 500);
        assert!(!fencing.charging());
    }

    #[test]
    fn the_guard_is_up_at_once_and_perfect_for_170_ms() {
        let mut fencing = Fencing::default();
        let guard = Hands {
            guard: true,
            ..hands(SWORD, false, 10)
        };
        fencing.step(&guard);
        assert_eq!(fencing.guard_ms, 10);
        assert!(is_perfect(u32::from(fencing.guard_ms)));
        for _ in 0..16 {
            fencing.step(&guard);
        }
        assert_eq!(fencing.guard_ms, 170);
        assert!(is_perfect(170));
        fencing.step(&guard);
        assert!(!is_perfect(u32::from(fencing.guard_ms)));
        assert!(!is_perfect(0), "no guard");
        // No blow while it is up
        let both = Hands {
            attack: true,
            ..guard
        };
        assert_eq!(fencing.step(&both).swing, None);
        fencing.step(&hands(SWORD, false, 10));
        assert_eq!(fencing.guard_ms, 0);
    }

    #[test]
    fn the_posture_drains_breaks_at_0_and_comes_back_after_900_ms_out_of_guard() {
        let mut fencing = Fencing::default();
        assert_eq!(posture_damage(Blow::Light, false, false), 18.0);
        assert_eq!(posture_damage(Blow::Light, true, false), 18.0 * 1.6);
        assert_eq!(posture_damage(Blow::Finisher, false, true), 15.0);
        assert!(!fencing.drain(posture_damage(Blow::Lunge, false, false)));
        assert_eq!(fencing.posture, 35.0);
        // Two blows of an axe break it
        assert!(!fencing.drain(posture_damage(Blow::Light, true, false)));
        assert!(fencing.drain(posture_damage(Blow::Light, true, false)));
        assert_eq!(fencing.posture, BROKEN_POSTURE);
        assert_eq!(u32::from(fencing.stagger_ms), BROKEN_STAGGER_MS);
        assert_eq!(u32::from(fencing.riposte_ms), BROKEN_RIPOSTE_MS);
        // Staggered: no blow, no guard
        let both = Hands {
            guard: true,
            ..hands(SWORD, true, 10)
        };
        assert_eq!(fencing.step(&both), Stepped::default());
        assert_eq!(fencing.guard_ms, 0);
        // Out of guard since the break: nothing back for 900 ms, then 28 a second
        run(&mut fencing, SWORD, false, 880);
        assert_eq!(fencing.posture, BROKEN_POSTURE);
        run(&mut fencing, SWORD, false, 1000);
        assert!((fencing.posture - (BROKEN_POSTURE + 28.0)).abs() < 0.01);
        run(&mut fencing, SWORD, false, 5000);
        assert_eq!(fencing.posture, MAX_POSTURE);
    }

    #[test]
    fn a_hitstun_stops_the_blows_and_the_guard_then_wears_off() {
        let mut fencing = Fencing::default();
        fencing.stun(Blow::Light.hitstun_ms());
        assert!(fencing.stunned());
        assert!(click(&mut fencing, SWORD, 230).is_empty());
        assert!(!fencing.stunned());
        assert_eq!(click(&mut fencing, SWORD, 10), [(10, Blow::Light)]);
        assert_eq!(Blow::Finisher.hitstun_ms(), 520);
        assert_eq!(Blow::Lunge.hitstun_ms(), 480);
    }

    #[test]
    fn the_hits_of_a_chain_scale_down_and_a_riposte_is_taken_once() {
        assert_eq!(chained_damage(10, 0), 10);
        assert_eq!(chained_damage(10, 1), 9);
        assert_eq!(chained_damage(10, 2), 7);
        assert_eq!(chained_damage(1, 5), 1);
        let mut fencing = Fencing::default();
        fencing.stagger(PARRIED_STAGGER_MS, PARRIED_RIPOSTE_MS);
        run(&mut fencing, SWORD, false, 1000);
        assert!(fencing.take_riposte());
        assert!(!fencing.take_riposte());
    }

    #[test]
    fn a_click_that_waits_lets_go_in_time_for_the_next_blow() {
        let mut fencing = Fencing::default();
        run(&mut fencing, SWORD, true, 10);
        run(&mut fencing, SWORD, true, 340);
        assert!(!fencing.wants_release());
        run(&mut fencing, SWORD, true, 10);
        assert!(fencing.wants_release());
    }

    #[test]
    fn the_way_a_thrown_player_holds_bends_its_throw_by_a_fifth_at_most() {
        let away = Vec2::X;
        assert_eq!(influenced(away, Vec2::ZERO), away);
        assert_eq!(influenced(away, Vec2::X), Vec2::X * 1.2);
        assert_eq!(influenced(away, Vec2::NEG_X), Vec2::X * 0.8);
        // Across, a slight bend to that side, hardly farther
        let across = influenced(away, Vec2::Y);
        let bend = across.y.atan2(across.x).to_degrees();
        assert!((11.0..12.0).contains(&bend), "{bend}");
        assert!(across.length() < 1.03);
        // Whatever the way held, between 0.8 and 1.2 as far
        for degrees in (0..360).step_by(15) {
            let held = Vec2::from_angle((degrees as f32).to_radians());
            let length = influenced(away, held).length();
            assert!(
                (0.8 - 1e-5..=1.2 + 1e-5).contains(&length),
                "{degrees}: {length}"
            );
        }
    }

    #[test]
    fn a_thrown_player_splats_into_a_wall_only_faster_than_6_5_blocks_a_second() {
        assert!(!splats(SPLAT_SPEED));
        assert!(splats(SPLAT_SPEED + 0.01));
        assert!(!splats(5.0), "a light blow's push");
        assert!(splats(10.0), "a finisher's");
        let mut fencing = Fencing {
            thrown: true,
            ..Fencing::default()
        };
        fencing.splat();
        assert!(!fencing.thrown);
        assert!(fencing.stunned());
        assert_eq!(u32::from(fencing.splat_ms), SPLAT_MS);
        // Down 650 ms, then up, its next hit taken a riposte for 1.1 s
        assert!(click(&mut fencing, SWORD, 630).is_empty());
        assert!(fencing.stunned());
        run(&mut fencing, SWORD, false, 10);
        assert!(!fencing.stunned());
        assert!(fencing.take_riposte());
    }

    #[test]
    fn a_landing_techs_when_the_key_was_pressed_less_than_220_ms_before_and_only_when_thrown() {
        // Pressed `before_ms` before the landing, in inputs of 10 ms
        let techs = |thrown: bool, before_ms: u32| {
            let mut fencing = Fencing {
                thrown,
                ..Fencing::default()
            };
            fencing.stun(Blow::Light.hitstun_ms());
            fencing.press_tech();
            run(&mut fencing, None, false, before_ms);
            fencing.tech()
        };
        assert!(techs(true, 0), "pressed as it lands");
        assert!(techs(true, 210));
        assert!(!techs(true, 220));
        assert!(!techs(true, 400));
        assert!(!techs(false, 50), "not thrown");
        // A tech ends the throw and the stun, and leaves the player untouchable 220 ms
        let mut fencing = Fencing {
            thrown: true,
            ..Fencing::default()
        };
        fencing.stun(Blow::Finisher.hitstun_ms());
        fencing.press_tech();
        assert!(fencing.tech());
        assert!(!fencing.thrown && !fencing.stunned());
        assert_eq!(u32::from(fencing.untouchable_ms), TECH_MS);
        assert!(!fencing.tech(), "once");
        run(&mut fencing, None, false, 220);
        assert_eq!(fencing.untouchable_ms, 0);
    }

    #[test]
    fn another_item_starts_the_recharge_and_the_chain_again() {
        let mut fencing = Fencing::default();
        click(&mut fencing, SWORD, 490);
        assert_eq!(fencing.recharge(AXE), 0.0);
        click(&mut fencing, AXE, 10);
        assert_eq!(fencing.chain, 0);
        assert!(fencing.recharge(AXE) < 0.1);
    }
}
