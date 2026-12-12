//! Flying a ship in space from its cockpit (`docs/rfcs/solar-system.md`,
//! `shared::vehicles::flight`): the mouse turns the attitude the pilot asks, which is what it
//! sees, and the ship follows with its gyroscopes. Who rides a ship there sees it from its deck,
//! whichever way it is turned.

use bevy::prelude::*;
use shared::players::constants::MAX_PITCH_DEGREES;
use shared::players::movement::Look;
use shared::players::Player;
use shared::vehicles::aboard::helm_of;
use shared::vehicles::flight::{in_space, is_ship, reference_velocity, Axes, Flight, Lock};
use shared::vehicles::parts::parts_of;
use shared::vehicles::{Vehicle, VehicleId};
use shared::world::solar::Frame;
use shared::world::ChunkMap;

use crate::camera::{view_rotation, CameraController, GravityTurn};
use crate::input::data::GameAction;
use crate::input::keyboard::{is_action_just_pressed, is_action_pressed};
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::CurrentPlayerMarker;
use crate::state::KeyMap;
use crate::ui::hud::UIMode;
use crate::world::solar::SolarSight;
use crate::world::ClientWorldMap;

/// How fast the roll keys turn a ship, in radians a second.
const ROLL_RATE: f32 = std::f32::consts::FRAC_PI_2;
/// The most the attitude asked goes ahead of the ship's, in radians: past half a turn, the ship
/// would come round the other way.
const MOST_AHEAD: f32 = 1.8;
/// How long the view takes to come back to the nose, as an exponential decay, in seconds.
const VIEW_BACK: f32 = 0.2;
/// How far from the middle of the view a body may be to be locked, in radians, over its own size.
const LOCK_REACH: f32 = 0.3;
/// How far a vehicle is a target, in blocks.
const VEHICLE_REACH: f32 = 512.0;

/// The local player as it rides a ship in space, and what it asks of it.
#[derive(Resource)]
pub struct Pilot {
    /// The ship it is aboard, while that one flies as in space (`flight::in_space`).
    ride: Option<Ride>,
    /// Whether the dampeners of its ships are on: it keeps them from a flight to the next.
    pub dampeners: bool,
    pub lock: Option<Lock>,
}

impl Default for Pilot {
    fn default() -> Self {
        Self {
            ride: None,
            dampeners: true,
            lock: None,
        }
    }
}

/// A ship in space, seen from aboard.
#[derive(Clone, Copy, Debug)]
pub struct Ride {
    pub ship: VehicleId,
    revision: u64,
    /// Whether the player sits at its helm.
    pub steers: bool,
    /// Whether the mouse turns the view alone: the free look key is held, or the ship is moored.
    pub free: bool,
    /// The turn of the ship as it was last drawn, and whether it was over the Earth.
    turn: Quat,
    on_earth: bool,
    /// The attitude asked, as a turn of the ship's grid: the ship's own for a passenger.
    nose: Quat,
    /// From a camera looking ahead to the axes of the grid: the helm's way.
    ahead: Quat,
    /// Where the view is, off the nose.
    look: Look,
}

impl Ride {
    /// Who boards `vehicle` seeing `view`, which it keeps as near as a look can.
    fn new(ship: VehicleId, vehicle: &Vehicle, steers: bool, on_earth: bool, view: Quat) -> Self {
        let turn = vehicle.pose.rotation;
        let ahead = if steers {
            Axes::of(&parts_of(vehicle.blocks())).rotation()
        } else {
            Quat::IDENTITY
        };
        Self {
            ship,
            revision: vehicle.revision(),
            steers,
            free: !steers,
            turn,
            on_earth,
            nose: turn,
            ahead,
            look: Look::upright((turn * ahead).inverse() * view, false),
        }
    }

    /// The turn of the camera.
    pub fn view(&self) -> Quat {
        self.nose * self.ahead * self.look.rotation()
    }

    /// Turns the attitude asked by `turn`, in the axes of a camera looking ahead.
    fn turn_nose(&mut self, turn: Quat) {
        self.nose = (self.nose * self.ahead * turn * self.ahead.inverse()).normalize();
    }

    /// Takes a move of the mouse, in radians to the left and down.
    pub fn mouse(&mut self, left: f32, down: f32) {
        if self.free {
            let most = MAX_PITCH_DEGREES.to_radians();
            self.look.yaw += left;
            self.look.pitch = (self.look.pitch + down).clamp(-most, most);
        } else {
            self.turn_nose(Quat::from_rotation_y(left) * Quat::from_rotation_x(-down));
        }
    }

    /// Follows the ship as it is drawn now, `secs` later: `roll` is how the roll keys are held,
    /// from -1 to 1 (to the right).
    fn follow(&mut self, vehicle: &Vehicle, on_earth: bool, roll: f32, free: bool, secs: f32) {
        let turn = vehicle.pose.rotation;
        if on_earth != self.on_earth {
            // it crossed between the Earth and space, whose axes differ: what it asked turns with
            // it (`Solar::crossing`)
            self.nose = turn * self.turn.inverse() * self.nose;
            self.on_earth = on_earth;
        }
        self.turn = turn;
        self.free = free || !self.steers || vehicle.anchored;
        if !self.steers || vehicle.anchored {
            self.nose = turn;
            return;
        }
        if !self.free {
            let left = (-secs / VIEW_BACK).exp();
            // the short way back
            self.look.yaw = (self.look.yaw + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            self.look.yaw *= left;
            self.look.pitch *= left;
        }
        if roll != 0.0 {
            self.turn_nose(Quat::from_rotation_z(-roll * ROLL_RATE * secs));
        }
        let lead = turn.angle_between(self.nose);
        if lead > MOST_AHEAD {
            self.nose = turn.slerp(self.nose, MOST_AHEAD / lead).normalize();
        }
    }
}

impl Pilot {
    /// The ship the player rides in space, at its helm or not.
    pub fn ride_mut(&mut self) -> Option<&mut Ride> {
        self.ride.as_mut()
    }

    /// Whether the player rides `ship` in space, at its helm or not.
    pub fn rides(&self, ship: VehicleId) -> bool {
        self.ride.is_some_and(|ride| ride.ship == ship)
    }

    /// The ship it flies as in space, from its helm.
    pub fn steering(&self) -> Option<&Ride> {
        self.ride.as_ref().filter(|ride| ride.steers)
    }

    /// What it asks of its ship (`PlayerFrameInput::flight`).
    fn flight(&self) -> Option<Flight> {
        self.steering().map(|ride| Flight {
            attitude: ride.nose,
            dampeners: self.dampeners,
            lock: self.lock,
        })
    }
}

/// Puts what the pilot asks into the inputs of the frame.
pub fn ask_flight(pilot: Res<Pilot>, mut inputs: ResMut<CurrentFrameInputs>) {
    inputs.0.flight = pilot.flight();
}

/// Follows the ship the player rides in space: its turns, the keys of its pilot, and the view as
/// the ship comes to space and leaves it, eased as a change of gravity is.
#[allow(clippy::too_many_arguments)]
pub fn ride_ships(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    (key_map, ui_mode): (Res<KeyMap>, Res<UIMode>),
    world: Res<ClientWorldMap>,
    sight: Res<SolarSight>,
    mut pilot: ResMut<Pilot>,
    mut turn: ResMut<GravityTurn>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    camera: Query<&CameraController>,
) {
    let (Ok(player), Ok(controller)) = (player.single(), camera.single()) else {
        pilot.ride = None;
        return;
    };
    let blocks = &world.blocks;
    let before = pilot.ride;
    let aboard = player.deck.and_then(|deck| {
        let vehicle = blocks.vehicles().get(deck.vehicle)?;
        let was = before.filter(|ride| ride.ship == deck.vehicle);
        let up = in_space(blocks, vehicle.pose.translation.y, was.is_some());
        // a gyroscope is looked for again when the blocks change
        let known = was.is_some_and(|ride| ride.revision == vehicle.revision());
        (up && (known || is_ship(vehicle))).then_some((deck.vehicle, vehicle))
    });
    let Some((id, vehicle)) = aboard else {
        if before.is_some() {
            pilot.ride = None;
            turn.begin();
        }
        return;
    };
    let steers = helm_of(player, blocks) == Some(id);
    let on_earth = blocks
        .solar()
        .is_none_or(|solar| solar.frame_of(vehicle.pose.translation) == Frame::Earth);
    let mut ride = match before {
        Some(ride) if ride.ship == id && ride.steers == steers => ride,
        _ => {
            let seen = Look {
                yaw: controller.angle_x,
                pitch: controller.angle_y,
            };
            let view = before.map_or_else(
                || view_rotation(controller.gravity, seen),
                |ride| ride.view(),
            );
            turn.begin();
            Ride::new(id, vehicle, steers, on_earth, view)
        }
    };
    ride.revision = vehicle.revision();
    let playing = *ui_mode == UIMode::Closed && steers;
    let held = |action| playing && is_action_pressed(action, &keys, &key_map);
    let pressed = |action| playing && is_action_just_pressed(action, &keys, &key_map);
    let roll =
        f32::from(i8::from(held(GameAction::RollRight)) - i8::from(held(GameAction::RollLeft)));
    ride.follow(
        vehicle,
        on_earth,
        roll,
        held(GameAction::FreeLook),
        time.delta_secs(),
    );
    pilot.ride = Some(ride);
    if pressed(GameAction::ToggleDampeners) {
        pilot.dampeners = !pilot.dampeners;
    }
    let targets = targets(blocks, &sight, vehicle.centre_of_mass(), id);
    // what is gone, or out of reach, is let go
    if !targets.iter().any(|target| Some(target.lock) == pilot.lock) {
        pilot.lock = None;
    }
    if pressed(GameAction::LockTarget) {
        pilot.lock = match pilot.lock {
            Some(_) => None,
            None => nearest_to(&targets, player.position, ride.view() * Vec3::NEG_Z),
        };
    }
}

/// A body one may lock: a planet, the Earth, another vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub lock: Lock,
    /// Its middle, in the map as the camera sees it, and its radius.
    pub at: Vec3,
    pub radius: f32,
    /// Its velocity, in the frame of the camera.
    pub velocity: Vec3,
}

/// The bodies a pilot at `from`, aboard the ship `own`, may lock. The Earth is none from its own
/// ground, which is no ball there.
pub fn targets(world: &ChunkMap, sight: &SolarSight, from: Vec3, own: VehicleId) -> Vec<Target> {
    let mut found = Vec::new();
    let sight = sight.0.as_ref();
    let clock = sight.map_or((0.0, false), |sight| (sight.time, sight.running));
    let anchor = sight.map_or(IVec2::ZERO, |sight| sight.anchor);
    let mut add = |lock: Lock, at: Vec3, radius: f32| {
        let velocity = reference_velocity(world, from, clock, anchor, Some(lock));
        found.push(Target {
            lock,
            at,
            radius,
            velocity: velocity.unwrap_or(Vec3::ZERO),
        });
    };
    if let Some(sight) = sight {
        if sight.frame != Frame::Earth {
            add(Lock::Earth, sight.earth(), sight.solar.earth);
        }
        for (rank, planet) in sight.solar.planets.iter().enumerate() {
            add(
                Lock::Planet(rank as u8),
                sight.planet(planet),
                planet.body.half,
            );
        }
    }
    for (id, vehicle) in world.vehicles().iter() {
        let at = vehicle.centre_of_mass();
        if id == own || at.distance(from) > VEHICLE_REACH {
            continue;
        }
        let size = vehicle
            .bounds()
            .map_or(1.0, |(lo, hi)| (hi - lo).as_vec3().length() / 2.0 + 0.5);
        add(Lock::Vehicle(id), at, size);
    }
    found
}

/// The target nearest to the middle of a view from `eye` along `look`: one the view is on wins
/// over those beside it, and of those the nearest.
fn nearest_to(targets: &[Target], eye: Vec3, look: Vec3) -> Option<Lock> {
    let off = |target: &Target| {
        let way = target.at - eye;
        let size = (target.radius / way.length().max(target.radius)).asin();
        (look.angle_between(way) - size).max(0.0)
    };
    targets
        .iter()
        .filter(|target| off(target) < LOCK_REACH)
        .min_by(|a, b| {
            let near = |target: &Target| target.at.distance(eye) - target.radius;
            off(a).total_cmp(&off(b)).then(near(a).total_cmp(&near(b)))
        })
        .map(|target| target.lock)
}

/// Forgets the ship of a session that ended, not whether its dampeners were on.
pub fn forget_the_ride(mut pilot: ResMut<Pilot>) {
    pilot.ride = None;
    pilot.lock = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::vehicles::parts::facing_block;
    use shared::vehicles::VehiclePose;
    use shared::world::BlockId;

    /// A ship of a cockpit facing `helm`, turned by `rotation`.
    fn ship(helm: IVec3, rotation: Quat) -> Vehicle {
        let blocks = [(IVec3::ZERO, facing_block(BlockId::VehicleCockpit, helm))];
        let pose = VehiclePose {
            translation: Vec3::ZERO,
            rotation,
        };
        Vehicle::from_blocks(blocks, pose)
    }

    const ID: VehicleId = VehicleId(1);

    /// The bugs caught: a mouse that turns the ship about the axes of the world and not its
    /// pilot's, or a helm that does not face the grid's `-Z` whose view looks aside.
    #[test]
    fn the_mouse_turns_the_view_the_way_it_moves_however_the_ship_is_turned() {
        for helm in [IVec3::NEG_Z, IVec3::X] {
            let turned = Quat::from_euler(EulerRot::YXZ, 1.0, 1.3, 2.5);
            let vehicle = ship(helm, turned);
            let ahead = turned * helm.as_vec3();
            let up = turned * Vec3::Y;
            let view = Transform::IDENTITY.looking_to(ahead, up).rotation;
            let mut ride = Ride::new(ID, &vehicle, true, false, view);
            ride.follow(&vehicle, false, 0.0, false, 0.01);
            assert!((ride.view() * Vec3::NEG_Z).dot(ahead) > 0.999);
            assert!((ride.view() * Vec3::Y).dot(up) > 0.999);
            let right = ahead.cross(up);
            ride.mouse(-0.2, 0.0);
            assert!((ride.view() * Vec3::NEG_Z).dot(right) > 0.1, "to the right");
            ride.mouse(0.2, -0.2);
            assert!((ride.view() * Vec3::NEG_Z).dot(up) > 0.1, "then up");
        }
    }

    /// The bug caught: a free look that turns the ship, or a view that does not come back to the
    /// nose.
    #[test]
    fn a_free_look_leaves_the_ship_alone_and_comes_back_to_its_nose() {
        let vehicle = ship(IVec3::NEG_Z, Quat::IDENTITY);
        let mut ride = Ride::new(ID, &vehicle, true, false, Quat::IDENTITY);
        ride.follow(&vehicle, false, 0.0, true, 0.01);
        ride.mouse(1.0, 0.5);
        assert!(ride.nose.angle_between(Quat::IDENTITY) < 1e-4);
        assert!(ride.view().angle_between(Quat::IDENTITY) > 0.5);
        for _ in 0..200 {
            ride.follow(&vehicle, false, 0.0, false, 0.01);
        }
        assert!(ride.view().angle_between(ride.nose) < 1e-2);
    }

    /// The bug caught: a pilot who looks past half a turn from a slow ship, which then comes round
    /// the other way.
    #[test]
    fn the_attitude_asked_never_gets_half_a_turn_ahead_of_the_ship() {
        let vehicle = ship(IVec3::NEG_Z, Quat::IDENTITY);
        let mut ride = Ride::new(ID, &vehicle, true, false, Quat::IDENTITY);
        for _ in 0..100 {
            ride.follow(&vehicle, false, 1.0, false, 0.05);
            ride.mouse(0.3, 0.1);
        }
        ride.follow(&vehicle, false, 0.0, false, 0.0);
        assert!(ride.nose.angle_between(Quat::IDENTITY) < 3.0);
    }

    /// The bug caught: a ship that swings round as it crosses from the Earth to space, whose axes
    /// are turned.
    #[test]
    fn a_crossing_turns_what_the_pilot_asks_with_the_ship() {
        let crossing = Quat::from_euler(EulerRot::YXZ, 0.4, 1.1, 0.0);
        let before = Quat::from_rotation_y(0.3);
        let mut ride = Ride::new(ID, &ship(IVec3::NEG_Z, before), true, true, before);
        ride.mouse(0.2, 0.1);
        let lead = before.inverse() * ride.nose;
        let after = crossing * before;
        ride.follow(&ship(IVec3::NEG_Z, after), false, 0.0, false, 0.0);
        assert!((after.inverse() * ride.nose).angle_between(lead) < 1e-3);
    }

    /// The bug caught: a small planet behind a large one, or beside the view, locked in place of
    /// the one looked at.
    #[test]
    fn the_lock_takes_the_nearest_body_the_pilot_looks_at() {
        let target = |rank, at, radius| Target {
            lock: Lock::Planet(rank),
            at,
            radius,
            velocity: Vec3::ZERO,
        };
        let bodies = [
            target(0, Vec3::new(0.0, 0.0, -5000.0), 200.0),
            target(1, Vec3::new(100.0, 0.0, -2000.0), 400.0),
            target(2, Vec3::new(2000.0, 0.0, 0.0), 200.0),
        ];
        let seen = |look: Vec3| nearest_to(&bodies, Vec3::ZERO, look);
        assert_eq!(seen(Vec3::NEG_Z), Some(Lock::Planet(1)));
        assert_eq!(seen(Vec3::X), Some(Lock::Planet(2)));
        assert_eq!(seen(Vec3::Z), None);
    }
}
