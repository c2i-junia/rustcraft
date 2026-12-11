//! The lightning of the thunderstorms: the strikes the server sends, the bolt each draws within
//! the render distance (`bolt.rs`, `render.rs`), and the flash of its strokes, which lights the
//! world, the sky and the clouds. The thunder is `audio::weather`'s.

use bevy::prelude::*;

use shared::world::LIGHTNING_REACH;

use crate::portal::approach::Approach;
use crate::portal::PortalCamera;
use crate::state::GameState;
use crate::world::celestial::smoothstep;
use crate::world::{granted_render_distance, RenderDistance, ServerRenderDistanceLimit};
use bolt::{Bolt, Strokes, CLOUD_BASE};

pub mod bolt;
pub mod render;

/// A lightning strike the server tells of: the block struck, and the seed of its shape.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strike {
    pub at: IVec3,
    pub seed: u32,
}

/// Within this distance, a strike flashes at its brightest; farther off, its flash fades with
/// the distance, down to `FARTHEST_FLASH`, then out from halfway to `LIGHTNING_REACH`, beyond
/// which the thunder is not heard either.
const NEAR: f32 = 40.;
const FARTHEST_FLASH: f32 = 0.12;

/// How bright the even light of a flash at its brightest is on screen, on a white face open to
/// the sky: a quarter of the overcast at noon, so that a flash by night lights the world dimly
/// and coldly, and one by day shows. The flash in the clouds and the bolt light more (the
/// shaders).
const FLASH_LIGHT: f32 = 0.15;

/// How much the eye opens to a flash at its brightest, in stops, with the physical sky.
const FLASH_EXPOSURE: f32 = 0.25;

/// The brightness to add to the ambient light for the even light of the flash `flash`, at the
/// exposure `ev100`: on screen, a light is its brightness times the exposure,
/// 1 / (1.2 * 2^ev100).
pub fn flash_ambient(flash: f32, ev100: f32) -> f32 {
    flash * FLASH_LIGHT * 1.2 * ev100.exp2()
}

/// How many stops brighter the exposure is during the flash `flash`.
pub fn flash_exposure(flash: f32) -> f32 {
    flash * FLASH_EXPOSURE
}

/// A strike being seen.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveStrike {
    pub at: IVec3,
    pub seed: u32,
    /// Seconds since it struck.
    pub age: f32,
    pub strokes: Strokes,
    /// The horizontal distance from the eye to the struck block, in blocks, when it struck.
    pub distance: f32,
    /// Its bolt, `None` beyond the render distance: only the clouds flash.
    pub bolt: Option<Bolt>,
}

impl LiveStrike {
    /// The strike `strike` seen from `eye`, with the chunks shown up to `reach` blocks away.
    pub fn new(strike: Strike, eye: Vec3, reach: f32) -> Self {
        let distance = strike.at.as_vec3().xz().distance(eye.xz());
        Self {
            at: strike.at,
            seed: strike.seed,
            age: 0.,
            strokes: Strokes::new(strike.seed),
            distance,
            bolt: (distance <= reach).then(|| Bolt::new(strike.at, strike.seed)),
        }
    }

    /// The strike `strike` seen from `eye` as `new` sees it, and also through the portals: its
    /// bolt is drawn when within `reach` of one of the `twins`, the middles of the twins the
    /// player approaches, around which the chunks are shown as far as around the player.
    pub fn seen(strike: Strike, eye: Vec3, twins: &[Vec3], reach: f32) -> Self {
        let mut seen = Self::new(strike, eye, reach);
        let by_a_twin = twins
            .iter()
            .any(|twin| strike.at.as_vec3().xz().distance(twin.xz()) <= reach);
        if seen.bolt.is_none() && by_a_twin {
            seen.bolt = Some(Bolt::new(strike.at, strike.seed));
        }
        seen
    }

    /// How bright its flash lights the world now, from 0 to 1.
    pub fn flash(&self) -> f32 {
        self.strokes.channel(self.age) * flash_strength(self.distance)
    }

    /// Where it flashes in the clouds: above the struck block, at the cloud base.
    pub fn cloud_point(&self) -> Vec3 {
        self.at.as_vec3().with_y(CLOUD_BASE) + Vec3::new(0.5, 0., 0.5)
    }

    fn over(&self) -> bool {
        self.age > self.strokes.life()
    }
}

/// How bright the flash of a strike `distance` blocks away is at its brightest, from 0 to 1.
pub fn flash_strength(distance: f32) -> f32 {
    let strength = (NEAR / distance.max(1.))
        .powf(0.75)
        .clamp(FARTHEST_FLASH, 1.);
    strength * (1. - smoothstep(0.5 * LIGHTNING_REACH, LIGHTNING_REACH, distance))
}

/// The strikes being seen.
#[derive(Resource, Default, Debug)]
pub struct Lightning {
    pub strikes: Vec<LiveStrike>,
    /// How far under a veil the player's camera is (`UnderVeil`): its clouds hide the flashes
    /// over them.
    pub under_veil: f32,
    /// How far above the weather of the vault the player's camera is
    /// (`vault_look::above_the_weather`): the flashes in the clouds under it light nothing of
    /// its sky.
    pub above_clouds: f32,
}

impl Lightning {
    /// How bright the flash of lightning is now, from 0: that of the brightest strike, none
    /// under a veil nor above the clouds of the vault.
    pub fn flash(&self) -> f32 {
        self.strikes
            .iter()
            .map(LiveStrike::flash)
            .fold(0., f32::max)
            * (1. - self.under_veil.clamp(0., 1.))
            * (1. - self.above_clouds.clamp(0., 1.))
    }

    /// The strike flashing the brightest now, if any flashes.
    pub fn brightest(&self) -> Option<&LiveStrike> {
        self.strikes
            .iter()
            .filter(|strike| strike.flash() > 0.)
            .max_by(|a, b| a.flash().total_cmp(&b.flash()))
    }

    /// Moves the strikes `secs` seconds on, and forgets those that are over.
    pub fn advance(&mut self, secs: f32) {
        for strike in &mut self.strikes {
            strike.age += secs;
        }
        self.strikes.retain(|strike| !strike.over());
    }
}

/// The lightning of the storms, while in game.
pub fn lightning_plugin(app: &mut App) {
    app.add_plugins(render::lightning_render_plugin)
        .init_resource::<Lightning>()
        .add_message::<Strike>()
        .add_systems(OnExit(GameState::Game), forget_strikes)
        // Before everything that reads the flash
        .add_systems(
            PreUpdate,
            (advance_strikes_system, receive_strikes_system)
                .chain()
                .run_if(in_state(GameState::Game)),
        );
}

/// How far the chunks are shown, in blocks: a bolt beyond it is not drawn.
pub fn shown_reach(
    render_distance: &RenderDistance,
    server_limit: Option<&ServerRenderDistanceLimit>,
) -> f32 {
    let chunks = granted_render_distance(Some(render_distance), server_limit);
    (chunks * shared::CHUNK_SIZE as u32) as f32
}

fn receive_strikes_system(
    mut strikes: MessageReader<Strike>,
    mut lightning: ResMut<Lightning>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    approach: Option<Res<Approach>>,
    render_distance: Res<RenderDistance>,
    server_limit: Option<Res<ServerRenderDistanceLimit>>,
) {
    let eye = cameras
        .iter()
        .next()
        .map_or(Vec3::ZERO, GlobalTransform::translation);
    let reach = shown_reach(&render_distance, server_limit.as_deref());
    let twins = approach.map_or_else(Vec::new, |approach| approach.twin_middles());
    for &strike in strikes.read() {
        lightning
            .strikes
            .push(LiveStrike::seen(strike, eye, &twins, reach));
    }
}

pub(crate) fn advance_strikes_system(time: Res<Time>, mut lightning: ResMut<Lightning>) {
    if !lightning.strikes.is_empty() {
        lightning.advance(time.delta_secs());
    }
}

fn forget_strikes(mut lightning: ResMut<Lightning>) {
    lightning.strikes.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strike(x: i32) -> Strike {
        Strike {
            at: IVec3::new(x, 70, 0),
            seed: 5,
        }
    }

    #[test]
    fn a_strike_within_the_render_distance_draws_its_bolt_and_one_beyond_only_flashes() {
        let near = LiveStrike::new(strike(50), Vec3::new(0., 75., 0.), 128.);
        assert_eq!(near.distance, 50.);
        assert_eq!(near.bolt, Some(Bolt::new(near.at, 5)));
        let far = LiveStrike::new(strike(150), Vec3::new(0., 75., 0.), 128.);
        assert_eq!(far.bolt, None);
        assert_eq!(far.cloud_point(), Vec3::new(150.5, CLOUD_BASE, 0.5));
    }

    /// Far from the player, a strike by a twin it approaches is seen through the portal, the
    /// chunks around the twin shown as far as around the player: its bolt is drawn.
    #[test]
    fn a_strike_by_an_approached_twin_draws_its_bolt() {
        let eye = Vec3::new(0., 75., 0.);
        let twin = Vec3::new(1000., 70., 0.);
        let by_twin = LiveStrike::seen(strike(1050), eye, &[twin], 128.);
        assert_eq!(by_twin.bolt, Some(Bolt::new(by_twin.at, 5)));
        // Its flash, which lights the player's world, still by its distance to the player
        assert_eq!(by_twin.distance, 1050.);
        assert_eq!(
            LiveStrike::seen(strike(1200), eye, &[twin], 128.).bolt,
            None
        );
        assert_eq!(
            LiveStrike::seen(strike(50), eye, &[], 128.),
            LiveStrike::new(strike(50), eye, 128.)
        );
    }

    #[test]
    fn a_flash_lights_the_world_as_brightly_on_screen_at_any_exposure() {
        assert_eq!(flash_ambient(0., 13.), 0.);
        assert_eq!(flash_exposure(0.), 0.);
        for ev100 in [9.4, 13.] {
            let on_screen = flash_ambient(1., ev100) / (1.2 * ev100.exp2());
            assert!((on_screen - FLASH_LIGHT).abs() < 1e-5);
        }
        assert!(flash_ambient(0.5, 13.) < flash_ambient(1., 13.));
        assert!(flash_exposure(1.) > 0.);
    }

    #[test]
    fn the_flash_is_brightest_close_by_and_fades_with_the_distance() {
        assert_eq!(flash_strength(16.), 1.);
        assert_eq!(flash_strength(40.), 1.);
        let mut before = 1.;
        for distance in [60., 100., 160., 300.] {
            let strength = flash_strength(distance);
            assert!(
                strength < before && strength >= FARTHEST_FLASH,
                "{distance}"
            );
            before = strength;
        }
        assert!((flash_strength(160.) - 0.35).abs() < 0.02);
    }

    #[test]
    fn a_strike_too_far_to_be_heard_does_not_flash() {
        assert!(flash_strength(LIGHTNING_REACH * 0.5) >= FARTHEST_FLASH);
        let mut before = FARTHEST_FLASH;
        for part in [0.6, 0.75, 0.9, 0.99] {
            let strength = flash_strength(LIGHTNING_REACH * part);
            assert!(strength < before && strength > 0., "{part}");
            before = strength;
        }
        assert_eq!(flash_strength(LIGHTNING_REACH), 0.);
        assert_eq!(flash_strength(5000.), 0.);
        let mut lightning = Lightning::default();
        lightning
            .strikes
            .push(LiveStrike::new(strike(1600), Vec3::ZERO, 128.));
        let peak = lightning.strikes[0].strokes.peaks().next().unwrap();
        lightning.advance(peak);
        assert_eq!(lightning.flash(), 0.);
        assert!(lightning.brightest().is_none());
    }

    #[test]
    fn the_flash_follows_the_strokes_of_the_brightest_strike_and_ends_with_them() {
        let mut lightning = Lightning::default();
        assert_eq!(lightning.flash(), 0.);
        assert!(lightning.brightest().is_none());
        lightning
            .strikes
            .push(LiveStrike::new(strike(30), Vec3::ZERO, 128.));
        let peak = lightning.strikes[0].strokes.peaks().next().unwrap();
        lightning.advance(peak);
        assert_eq!(lightning.flash(), 1.);
        lightning
            .strikes
            .push(LiveStrike::new(strike(150), Vec3::ZERO, 128.));
        assert_eq!(lightning.brightest().unwrap().distance, 30.);
        lightning.advance(1.);
        assert!(lightning.strikes.is_empty());
        assert_eq!(lightning.flash(), 0.);
    }
}
