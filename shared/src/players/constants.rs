// Vertical motion is in blocks per second and is integrated with the frame delta.
//
// A jump rises like in Minecraft: 1.25 blocks, the top reached in about 0.3 s. The jump
// velocity is the one that peaks there under `GRAVITY`: v = sqrt(2 * 30 * 1.25) = 8.66.
// The upward velocity is capped at 54 blocks/s.
pub const GRAVITY: f32 = -30.0;
pub const JUMP_VELOCITY: f32 = 8.66;
pub const MAX_UPWARD_VELOCITY: f32 = 54.0;
/// The fastest a player or a mob falls, in blocks/s: the speed a dropped item tends to under
/// its drag (`dropped_items`), near Minecraft's 78. Reached after a fall of 90 blocks, or soon
/// between a floor and a ceiling portal, which would otherwise speed a fall up for ever.
pub const TERMINAL_VELOCITY: f32 = 73.5;
/// Below this weight (`Player::weight`, a share of `GRAVITY`) a player drifts: it keeps its
/// velocity on all three axes, never stands nor falls, and its walking keys do nothing.
pub const DRIFT_WEIGHT: f32 = 0.02;
/// The fastest a drifting player goes, in blocks/s, along any way.
pub const DRIFT_TOP_SPEED: f32 = 60.0;
/// The speed a drifting player pushes off a block it touches at, along its look, with a press
/// of jump, in blocks/s: a walk's.
pub const PUSH_SPEED: f32 = 5.0;
pub const FLY_SPEED_MULTIPLIER: f32 = 4.0;
pub const SPEED: f32 = 5.0;
/// Height of a player's eyes above the centre of its box, standing: where the client puts its
/// first-person camera.
pub const EYE_HEIGHT: f32 = 0.8;
/// How far up or down a player may look, in degrees from the horizontal.
pub const MAX_PITCH_DEGREES: f32 = 89.0;
/// Speed of a sprinting player on foot, against `SPEED`: 1.3 times, as in Minecraft.
pub const SPRINT_SPEED_MULTIPLIER: f32 = 1.3;
/// Speed of a sprinting player in flight, against the flying speed: twice, as in Minecraft.
pub const FLY_SPRINT_SPEED_MULTIPLIER: f32 = 2.0;
/// Speed of a sneaking player relative to walking.
pub const SNEAK_SPEED_MULTIPLIER: f32 = 0.3;
/// How far below the feet a sneaking player looks for the ground it may not walk off.
pub const SNEAK_GROUND_PROBE: f32 = 0.1;

// In water, the gravity is weaker and a drag brakes the vertical velocity: the velocity tends
// to `WATER_GRAVITY / WATER_DRAG` = -2 blocks/s, and a fall into water is soon slowed down.
pub const WATER_GRAVITY: f32 = -6.0;
/// Share of the vertical velocity lost per second in water.
pub const WATER_DRAG: f32 = 3.0;
/// Upward velocity of a player holding jump in water, in blocks/s.
pub const SWIM_UP_VELOCITY: f32 = 4.0;
/// Upward velocity of a swimmer pushing against a block while holding jump, enough to rise
/// 1.2 blocks out of the water (v² / 2g = 8.5² / 60) and climb onto the shore.
pub const WATER_EXIT_VELOCITY: f32 = 8.5;
pub const WATER_SPEED_MULTIPLIER: f32 = 0.6;
/// Lava is thicker: a player in it walks at this part of its speed, and cannot swim faster.
pub const LAVA_SPEED_MULTIPLIER: f32 = 0.3;
/// Downward velocity of a player holding sneak in water, in blocks/s.
pub const SWIM_DOWN_VELOCITY: f32 = -4.0;
/// Speed of a swimming player, along where it looks, in blocks/s: faster than walking in the
/// water, slower than sprinting on land.
pub const SWIM_SPEED: f32 = 4.5;
/// The current of falling water (`FALLING_LEVEL`), in blocks/s: a body in it sinks toward this
/// speed, and swimming or jumping only slows that down, so that a waterfall is not climbed.
pub const FALLS_CURRENT: f32 = -6.0;

/// Height of a sneaking body, relative to a standing one: its eyes go down with it.
pub const SNEAK_BODY_SCALE: f32 = 0.8;

/// How fast a player grabbed by a Drowner is dragged down in a liquid, in blocks/s.
pub const DRAG_SPEED: f32 = 1.0;
/// How long a Drowner's grab drags the player down, in ms of input: 40 ticks.
pub const DRAG_MS: u32 = 2000;

// Momentum (`movement::brake_on_the_ground`): the horizontal velocity of a walker is what moves
// it beyond its walking. Up to `walking_limit` it is dropped on the ground at once, so that
// walking stays as crisp as ever; above it, the ground brakes it back to that speed.
/// The share of the speed above the walking limit the ground takes per second, while the
/// player goes on or lets go of the keys: what a landing at twice the sprint keeps bleeds in
/// about 0.9 s.
pub const GROUND_BLEED: f32 = 2.5;
/// While the keys pull against the velocity, the share per second of the way to a walk the
/// other way: twice the sprint is braked to it in less than a tenth of a second.
pub const GROUND_BRAKE: f32 = 9.0;
/// What the ground takes besides, in blocks/s per second, so that the braking ends.
pub const GROUND_BLEED_FLOOR: f32 = 2.0;
/// How fast a velocity above the walking limit turns to where the keys lead on the ground, as
/// a share of the way per second.
pub const GROUND_STEER: f32 = 4.0;

/// How long after walking off an edge a jump still leaves it, in ms of input.
pub const COYOTE_MS: u32 = 100;
/// How long before landing a jump pressed in the air is kept for the landing, in ms of input.
pub const JUMP_BUFFER_MS: u32 = 120;

/// How long before or after a hard landing (one whose fall hurts) a press of the slide and roll
/// key (`NetworkAction::SlideOrRoll`) rolls, in ms of input. The fall of a hard landing hurts at the end of that time, or with the roll.
pub const ROLL_WINDOW_MS: u32 = 150;
/// The share of the speed of the impact a roll turns into speed forward, and the most it gives.
pub const ROLL_IMPACT_SHARE: f32 = 0.5;
pub const ROLL_MAX_GAIN: f32 = 8.0;
/// The share of the blocks fallen beyond the safe height a roll takes off the fall: half the
/// damage.
pub const ROLL_ABSORBED: f32 = 0.5;
/// How long a roll shows, in ms.
pub const ROLL_MS: u32 = 450;

// The slide (`movement::update_slide`): sneak pressed while sprinting on the ground.
/// The speed a slide starts at, against the walking limit (`walking_limit`), when the player
/// does not already go faster: a small push, as the body drops.
pub const SLIDE_START_BOOST: f32 = 1.05;
/// The share of its speed a slide loses per second on flat ground, and what it loses besides, in
/// blocks/s per second: from a sprint, it slows to a walk in about a second, 6 blocks on.
pub const SLIDE_FRICTION: f32 = 0.25;
pub const SLIDE_FRICTION_FLOOR: f32 = 0.3;
/// How fast a slide speeds up down a slope of one block per block, in blocks/s per second, and
/// slows down up it: a share of the gravity, as along a slope at 45°.
pub const SLIDE_DOWNHILL: f32 = 14.0;
/// How far ahead of the feet the slope a slide is on is read, in blocks.
pub const SLIDE_SLOPE_PROBE: f32 = 0.75;
/// The fastest a slope speeds a slide up to, in blocks/s.
pub const SLIDE_TOP_SPEED: f32 = 16.0;
/// Height of a sliding body, relative to a standing one: lower than a sneak, its eyes with it.
pub const SLIDE_BODY_SCALE: f32 = 0.55;
/// The share of the horizontal speed a jump out of a slide adds: a long jump.
pub const LONG_JUMP_BOOST: f32 = 0.1;
/// The speed in blocks/s up to which a long jump adds `LONG_JUMP_BOOST`: twice the sprint. A
/// chain of slides and long jumps does not speed up for ever.
pub const LONG_JUMP_TOP_SPEED: f32 = 13.0;

// The mantle (`movement::start_mantle`): a ledge the player goes into in the air.
/// How long a mantle lasts, in ms of input: it rises for `MANTLE_RISE_SHARE` of it, then goes
/// forward onto the ledge.
pub const MANTLE_MS: u32 = 200;
pub const MANTLE_RISE_SHARE: f32 = 0.6;
/// The highest a ledge may be above the feet to be mantled, in blocks: a jump at a wall of 2
/// reaches it, one at a wall of 3 does not.
pub const MANTLE_MAX_RISE: f32 = 1.6;
/// The fastest a player may fall and still catch a ledge, in blocks/s: a fall of 4 blocks.
pub const MANTLE_MAX_FALL_SPEED: f32 = 15.0;
/// The share of its speed toward the ledge a player keeps out of a mantle.
pub const MANTLE_KEPT_SPEED: f32 = 0.75;

// The wall-kick (`movement::wall_kick`): jump pressed in the air against a wall.
/// How many wall-kicks a player has before it touches the ground again.
pub const WALL_KICKS: u8 = 2;
/// The velocity a wall-kick gives up, a little more than a jump's, and away from the wall, in
/// blocks/s.
pub const WALL_KICK_UP: f32 = 9.0;
pub const WALL_KICK_AWAY: f32 = 7.5;
/// How far from a wall the side of the body may be to kick off it, or a ledge ahead of it to
/// mantle it, in blocks: a fast player is stopped up to a step of its move short of a wall.
pub const WALL_REACH: f32 = 0.3;
/// How long a wall-kick shows, in ms, during which the keys do not pull the player back toward
/// the wall.
pub const WALL_KICK_MS: u32 = 250;

// The Ember Wings (`movement::flap`, `movement::ember_dive`, `thermal`): the flaps, the dive and
// the thermals of a glide.
/// How many flaps the wings have before the player touches the ground again or rides a thermal.
pub const FLAPS: u8 = 3;
/// The velocity a flap adds up and forward along the look, in blocks/s: together about 9, as in
/// the study's prototype. Gliding at the horizon, a flap gains about 4 blocks of height.
pub const FLAP_UP: f32 = 7.5;
pub const FLAP_FORWARD: f32 = 5.0;
/// How steeply a glider looks down to dive, as the sine of its pitch (60°), and how far it must
/// look back up to pull out of it (30°): between the two, the dive holds.
pub const DIVE_STEEP: f32 = 0.866;
pub const DIVE_PULL_OUT: f32 = 0.5;
/// How long a dive must last, in ms of input, for its pull-out to give a burst.
pub const DIVE_MIN_MS: u32 = 500;
/// The share of its speed the burst of an ember dive adds forward, and the most it adds, in
/// blocks/s: once per dive.
pub const DIVE_BONUS: f32 = 0.15;
pub const DIVE_MAX_GAIN: f32 = 6.0;
/// How long the burst of an ember dive shows, in ms: its sparks and its sound.
pub const DIVE_BURST_MS: u32 = 400;
/// How deep under the feet of a glider a heat source is looked for, in blocks (`thermal`).
pub const THERMAL_SCAN_DEPTH: i32 = 32;
/// The lift of a thermal at its strongest, in blocks/s per second, which eases off as the
/// glider rises near `THERMAL_RISE` times the strength, over `THERMAL_EASE` blocks/s: about 8
/// blocks/s up low over lava.
pub const THERMAL_LIFT: f32 = 14.0;
pub const THERMAL_RISE: f32 = 11.0;
pub const THERMAL_EASE: f32 = 4.0;
/// How many blocks under the top of its reach a thermal fades from full to nothing.
pub const THERMAL_FADE: f32 = 16.0;
/// How long a glider rides a thermal for each flap it gives back, in ms of input.
pub const THERMAL_RECHARGE_MS: u32 = 800;

// The chain grapple (`grapple`, `docs/rfcs/grapple.md`): a press of the key of the accessory
// throws a hook along the look, which holds on its own; held, the chain pulls the player in.
/// How far the hook reaches from the eyes, in blocks.
pub const GRAPPLE_REACH: f32 = 18.0;
/// The shortest the chain is pulled in to, from the hook to the centre of the body, in blocks:
/// the head stays clear of a ceiling the hook holds.
pub const ROPE_MIN_LENGTH: f32 = 1.5;
/// How long the key of the accessory is held before the chain pulls, in ms of input: a tap only
/// throws.
pub const GRAPPLE_HOLD_MS: u32 = 160;
/// How fast a held key pulls the chain in, in blocks/s: from the first speed to the top one over
/// `GRAPPLE_PULL_RAMP_MS` of pulling, as a winch gathering speed.
pub const GRAPPLE_PULL_START: f32 = 10.0;
pub const GRAPPLE_PULL_TOP: f32 = 24.0;
pub const GRAPPLE_PULL_RAMP_MS: u32 = 350;
/// How fast a chain caught too long for its swing takes itself in to the length that passes over
/// the blocks (`grapple::swing_length`), in blocks/s: a hook thrown from the ground lifts.
pub const GRAPPLE_LIFT: f32 = 14.0;
/// How far over the blocks a swing keeps the feet, in blocks.
pub const GRAPPLE_CLEARANCE: f32 = 1.0;
/// The shortest chain a swing takes itself in to, in blocks: under a hook lower than that, the
/// swing goes as it is.
pub const GRAPPLE_MIN_SWING: f32 = 2.5;
/// The fastest the chain pulls back a player beyond its length, in blocks/s, but for a pull.
pub const ROPE_MAX_PULL: f32 = 12.0;
/// How hard the movement keys push a swing along its arc, in blocks/s per second.
pub const GRAPPLE_PUMP: f32 = 11.0;
/// The share of its speed along the arc a swing loses per second, the back key held.
pub const GRAPPLE_STEADY: f32 = 2.5;
/// How fast sneak lets the chain out in the air, in blocks/s, up to the reach of its grapple.
pub const GRAPPLE_LET_OUT: f32 = 6.0;
/// The speed up a press of jump lets the chain go with, in the air, in blocks/s: about a third
/// of a jump's height.
pub const GRAPPLE_HOP: f32 = 5.5;
/// How near the hook a pull sets the player down on the ledge the hook holds, in blocks.
pub const GRAPPLE_VAULT_REACH: f32 = 2.4;
/// How far under the top of its block's column a hook on the side of a block still holds a
/// ledge, in blocks.
pub const GRAPPLE_LEDGE_LIP: f32 = 2.5;
/// The speed onto the ledge a vault ends with, in blocks/s.
pub const GRAPPLE_VAULT_EXIT: f32 = 2.0;
/// How long a throw shows, in ms: the hook flies out, or falls back from a miss (the client's).
pub const GRAPPLE_THROW_MS: u32 = 250;

// The bounce mushroom (`movement::bounce`): a landing on its cap throws the player back up, the
// higher the harder it landed. The study's feel: about 14 blocks from any landing, a little more
// from a long fall, never more than a third higher.
/// How high a landing on a bounce cap throws the player, in blocks above the cap.
pub const BOUNCE_HEIGHT: f32 = 14.0;
/// The blocks of height a bounce gains per block fallen onto the cap.
pub const BOUNCE_GAIN: f32 = 0.5;
/// The highest a bounce throws, in blocks: bounces in a row grow to it and stay there.
pub const BOUNCE_MAX_HEIGHT: f32 = 24.0;
/// How long a bounce shows, in ms of input: the client squashes the cap and puffs spores.
pub const BOUNCE_SHOW_MS: u32 = 300;

// The zipline (`zipline`): a player hangs under a cable by a press of use next to it, and
// slides along it by its gravity, braked by the pulley and the air.
/// How far from the hands a cable is caught, in blocks.
pub const ZIP_GRAB: f32 = 1.6;
/// How far above the head the hands hold the cable, in blocks: a body 1.8 high hangs 1.2 under it.
pub const ZIP_HANDS_ABOVE_HEAD: f32 = 0.3;
/// The friction of the pulley, in blocks/s per second: a cable sloping less than 2° holds a
/// player still, and a level one stops a player at 10 blocks/s in about 6 s.
pub const ZIP_ROLL: f32 = 1.0;
/// The drag of the air on a rider, the share of its speed it takes per second: down a cable
/// sloping 10°, a rider reaches about 19 blocks/s over 48 blocks.
pub const ZIP_DRAG: f32 = 0.04;
/// How hard forward and back pull the rider along the cable by hand, in blocks/s per second,
/// the way it looks along it, up to `ZIP_HAND_SPEED`; against the slide they brake it.
pub const ZIP_NUDGE: f32 = 3.0;
pub const ZIP_HAND_SPEED: f32 = 4.0;
/// The fastest a rider goes along a cable, in blocks/s.
pub const ZIP_TOP_SPEED: f32 = 30.0;

// The species of wings (`wings`): the Storm Wings' dash, the Veil Wings' hover.
/// How long a thunderstorm takes to fill the charge of the Storm Wings worn, in ms of input.
pub const STORM_CHARGE_MS: u32 = 8000;
/// How fast the dash of the Storm Wings goes straight along the look, in blocks/s, and for how
/// long, in ms: about 11 blocks without gravity.
pub const STORM_DASH_SPEED: f32 = 36.0;
pub const STORM_DASH_MS: u32 = 300;
/// How long the Veil Wings hover in all before the player touches the ground again, in ms of
/// input: a thermal gives it back as it gives flaps.
pub const VEIL_HOVER_MS: u32 = 3000;
/// The sink a hover eases toward, in blocks/s, and how fast, per second; how much of the speed
/// across it brakes, per second.
pub const VEIL_HOVER_SINK: f32 = 0.5;
pub const VEIL_HOVER_GRIP: f32 = 6.0;
pub const VEIL_HOVER_BRAKE: f32 = 1.5;

// The wind rivers (`wings::ride_wind`, `world::wind`): the air carries a glider along them.
/// The speed a river carries a glider at along its axis, in blocks/s, and how fast it brings it
/// there, per second (the study's prototype: 18 and 1.6).
pub const WIND_SPEED: f32 = 18.0;
pub const WIND_GRIP: f32 = 1.6;
/// How fast a river pulls a glider toward its axis, per second, by the blocks it is off it.
pub const WIND_CENTRING: f32 = 1.2;

// The ether runes (`ether`, `world::ether`): the passage spells of the spells study, cast from
// runes until the glyphs are decided. The study's prototype: a blink of 5 blocks, swept by
// quarters, every 1.2 s.
/// How far the ether step blinks along the look, at most, in blocks, how finely the way is
/// swept for the body's box, and the shortest way that is a blink: shorter, the rune rests not.
pub const BLINK_RANGE: f32 = 5.0;
pub const BLINK_SWEEP_STEP: f32 = 0.25;
pub const BLINK_MIN: f32 = 0.5;
/// How long the Rune of the Ether Step rests after a blink, in ms of input.
pub const BLINK_COOLDOWN_MS: u32 = 1200;
/// How long a blink shows, in ms: its afterimages (the client's).
pub const BLINK_SHOW_MS: u32 = 400;
/// How long a rising column stands, in ms, how wide it is from its axis and how high over its
/// base, in blocks, and over how many blocks under its top its lift fades.
pub const COLUMN_MS: u32 = 6000;
pub const COLUMN_RADIUS: f32 = 2.0;
pub const COLUMN_HEIGHT: f32 = 20.0;
pub const COLUMN_FADE: f32 = 4.0;
/// How long the Rune of the Rising Column rests after a cast, in ms of input: longer than the
/// column stands, so that two never stack.
pub const COLUMN_COOLDOWN_MS: u32 = 10_000;
/// The speed a rising column carries a walker up at, in blocks/s by its strength (about 3.5 s
/// to its top), the speed it lets one that sneaks down at, and how fast it brings either there,
/// per second.
pub const COLUMN_RISE: f32 = 6.0;
pub const COLUMN_SINK: f32 = 2.0;
pub const COLUMN_GRIP: f32 = 5.0;
/// How long an ether bridge stays open, in ms of input, how long its rune rests from the cast,
/// and how long each slab it lays lasts once its caster is off it.
pub const BRIDGE_MS: u32 = 5000;
pub const BRIDGE_COOLDOWN_MS: u32 = 8000;
pub const BRIDGE_SLAB_MS: u32 = 3000;
/// How far above the top of its level a caster's feet may be for its bridge to lay a slab under
/// them, in blocks, beyond the fall of the input: a jump lands back on the bridge.
pub const BRIDGE_CATCH: f32 = 0.1;
/// The light tether (`grapple::GrappleTier`): the chain grapple's later tier, reaching further.
pub const TETHER_REACH: f32 = 28.0;

// The ice axes (`ice_axes`): any wall climbed with an axe in each hand, on a stamina that only
// the ground gives back. A ladder is climbed at 3 blocks/s; a wall bitten into is slower up and
// a little faster down.
/// How fast a climber goes up, down and along its wall, in blocks/s.
pub const CLIMB_UP_SPEED: f32 = 2.0;
pub const CLIMB_DOWN_SPEED: f32 = 3.0;
pub const CLIMB_SIDE_SPEED: f32 = 1.5;
/// The stamina of a climb, in ms of moving on the wall: 20 blocks up from the ground.
pub const CLIMB_STAMINA_MS: u32 = 10_000;
/// Holding still on the wall spends the stamina this many times slower: 40 s hanging.
pub const CLIMB_HOLD_SHARE: u32 = 4;
/// How many ms of stamina each ms on the ground gives back: full in 2 s.
pub const CLIMB_REFILL: u32 = 5;
/// Out of stamina, the axes slip down the wall at this speed, in blocks/s, for this long, in
/// ms, then let go.
pub const CLIMB_SLIP_SPEED: f32 = 1.0;
pub const CLIMB_SLIP_MS: u32 = 1500;
/// A climber moving bites the wall anew every this many ms (and once as it catches it): the
/// client hears and shows each bite, and each wears both axes a point.
pub const CLIMB_BITE_MS: u32 = 500;

// The air accessories (`air_moves`, `docs/rfcs/air-accessories.md`): the Gust Anklet's air
// jump and the Rocket Boots' thrust.
/// How many air jumps the Gust Anklet gives before the player touches the ground again, or a
/// wall-kick, a bounce, a ladder, a liquid, a hooked grapple, a zipline or the ice axes give
/// them back.
pub const AIR_JUMPS: u8 = 1;
/// Below this vertical velocity, in blocks/s, a held jump in the air thrusts with the Rocket
/// Boots, and they push no faster: rising faster, the jump carries the player on its own.
pub const ROCKET_ENGAGE: f32 = 2.0;
/// The push of the Rocket Boots, in blocks/s per second: 15 net of the gravity, which brakes a
/// fall. A held sprint jump climbs to about 4.2 blocks on it.
pub const ROCKET_THRUST: f32 = 45.0;
/// The fuel of the Rocket Boots, in ms of thrust.
pub const ROCKET_FUEL_MS: u32 = 1000;
/// How many ms of fuel each ms on the ground gives back: full in half a second.
pub const ROCKET_REFUEL: u32 = 2;
/// How long the fuel takes to fill over a thermal or in a rising column, in ms of input: at the
/// rate a thermal gives the flaps back, all of them in `FLAPS` times `THERMAL_RECHARGE_MS`.
pub const ROCKET_THERMAL_REFUEL_MS: u32 = FLAPS as u32 * THERMAL_RECHARGE_MS;
/// The push of the Rocket Boots along the look of a glider on the Ember or the Storm Wings, in
/// blocks/s per second: a whole tank adds 8 blocks/s to a glide.
pub const ROCKET_GLIDE_THRUST: f32 = 8.0;

// The body of the air accessories (`air_moves`): the Down Cape's slow fall, the Spring Soles'
// charged jump and the Anvil Heels' slam.
/// The fastest the Down Cape lets a player fall, in blocks/s, while jump is held: its landing
/// hurts as a fall of `impact_height(CAPE_FALL)`, a quarter block.
pub const CAPE_FALL: f32 = 4.0;
/// How long sneak is held on the ground with the Spring Soles worn before a jump is charged,
/// in ms of input.
pub const SPRING_CHARGE_MS: u32 = 600;
/// How high a charged jump of the Spring Soles rises, in blocks: it leaves at 14.5 blocks/s.
pub const SPRING_HEIGHT: f32 = 3.5;
/// How much higher a bounce cap throws a player wearing the Spring Soles.
pub const SPRING_BOUNCE: f32 = 1.3;
/// How much lower a player charging the Spring Soles crouches than a sneak, at the full charge:
/// the client shows it.
pub const SPRING_BODY_SCALE: f32 = 0.65;
/// The least air below the feet, in blocks, for a press of sneak to slam with the Anvil Heels.
pub const SLAM_MIN_DROP: f32 = 3.0;
/// How fast a slam drops the player straight down, in blocks/s.
pub const SLAM_SPEED: f32 = 35.0;
/// How far from where a slam lands, in blocks, the creatures and the other players are pushed
/// back and hurt by `SLAM_DAMAGE` points (the server's `mob::combat::slam`).
pub const SLAM_RADIUS: f32 = 3.0;
pub const SLAM_DAMAGE: u32 = 4;
/// How high a jump pressed as a slam lands bounces, in blocks.
pub const SLAM_BOUNCE_HEIGHT: f32 = 2.0;

// The active air accessories (`air_moves`): the Gust Bellows' gust and the Dash Bracer's dash.
/// How fast a gust of the Gust Bellows throws the player opposite to its look, in blocks/s,
/// added to its velocity.
pub const GUST_RECOIL: f32 = 10.0;
/// The gusts the bellows hold, and the ms on the ground that give one back.
pub const GUST_CHARGES: u32 = 3;
pub const GUST_RECHARGE_MS: u32 = 1000;
/// How far along the look, in blocks, and how wide, in degrees from side to side, the cone a
/// gust pushes the creatures, the other players and the dropped items in (the server's
/// `mob::combat::gust`).
pub const GUST_RANGE: f32 = 6.0;
pub const GUST_CONE_DEGREES: f32 = 60.0;
/// How fast a gust throws what it pushes away, in blocks/s, and up, so that it leaves the
/// ground.
pub const GUST_PUSH: f32 = 12.0;
pub const GUST_LIFT: f32 = 4.0;
/// How fast and how long a dash of the Dash Bracer goes, across: 5 blocks.
pub const DASH_SPEED: f32 = 25.0;
pub const DASH_MS: u32 = 200;
/// The horizontal speed a dash leaves the player with, in its heading, in blocks/s.
pub const DASH_EXIT: f32 = 9.0;
/// The ms of input between the starts of two dashes.
pub const DASH_COOLDOWN_MS: u32 = 1200;

// The accessories of weightlessness (`space_moves`, `docs/rfcs/space-floating.md`): the
// jetpack and the magnetic boots.
/// Below this weight the jetpack thrusts and the magnetic boots catch: never in the world's
/// full gravity, so that the jetpack does not stand for Creative flight, but on the sky islets
/// (`bodies`), which pull with less. At least it, standing, the jetpack fills again.
pub const JETPACK_MAX_WEIGHT: f32 = 0.6;
/// The push of the jetpack, in blocks/s per second, along where its keys lead, and the brake of
/// its dampeners.
pub const JETPACK_THRUST: f32 = 15.0;
/// The fuel of the jetpack, in ms of full thrust or braking.
pub const JETPACK_FUEL_MS: u32 = 30_000;
/// How many ms of fuel each ms standing where the world weighs gives back: full in 5 s.
pub const JETPACK_REFUEL: u32 = 6;
/// How near a side of the box of a body that weighs little a block must be for the magnetic
/// boots to catch it, in blocks: a body against it, not one leaving it.
pub const MAGNET_REACH: f32 = 0.05;
/// How far under the feet of a body the magnetic boots hold a block must be for them to keep
/// holding, in blocks: a step down holds, an edge walked off lets go.
pub const MAGNET_GRIP: f32 = 1.0;
