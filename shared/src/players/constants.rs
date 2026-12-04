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

/// How long before or after a hard landing (one whose fall hurts) a press of sneak rolls, in ms
/// of input. The fall of a hard landing hurts at the end of that time, or with the roll.
pub const ROLL_WINDOW_MS: u32 = 150;
/// The share of the speed of the impact a roll turns into speed forward, and the most it gives.
pub const ROLL_IMPACT_SHARE: f32 = 0.5;
pub const ROLL_MAX_GAIN: f32 = 8.0;
/// The share of the blocks fallen beyond the safe height a roll takes off the fall: half the
/// damage.
pub const ROLL_ABSORBED: f32 = 0.5;
/// How long a roll shows, in ms.
pub const ROLL_MS: u32 = 450;
