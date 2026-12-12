//! How the solar system is drawn (`docs/rfcs/solar-system.md`), from the ground, from the open
//! space and from the planets: the balls of the Earth and of the planets (`ball`), their grounds
//! baked into maps (`bake`), the ring of asteroids from afar (`belt`), and the sky they are in
//! (`sky`). All of it is placed by `SolarSight`; a world without a system has none of it.

use bevy::asset::load_embedded_asset;
use bevy::prelude::*;

use crate::shader_assets::embed_shader;
use crate::state::{GameSet, GameState};

pub mod bake;
pub mod ball;
pub mod belt;
pub mod sky;
pub mod survey;
#[cfg(test)]
mod tests;

pub fn solar_look_plugin(app: &mut App) {
    // `rustcraft::ball`, found by name once loaded: its handle is kept for good
    embed_shader!(app, "surface.wgsl");
    std::mem::forget::<Handle<Shader>>(load_embedded_asset!(&*app, "surface.wgsl"));
    embed_shader!(app, "ball.wgsl");
    embed_shader!(app, "halo.wgsl");
    embed_shader!(app, "belt.wgsl");
    app.add_plugins((
        MaterialPlugin::<ball::BallMaterial>::default(),
        MaterialPlugin::<ball::HaloMaterial>::default(),
        MaterialPlugin::<belt::BeltMaterial>::default(),
    ))
    .init_resource::<sky::SolarSky>()
    .init_resource::<ball::BallBakes>()
    .init_resource::<survey::Survey>()
    .add_systems(
        Update,
        (
            survey::survey_system,
            ball::bake_system,
            ball::balls_system,
            belt::belt_system,
        )
            .chain()
            .after(GameSet::Camera)
            .after(super::globe::globe_system)
            .run_if(in_state(GameState::Game)),
    )
    .add_systems(
        OnExit(GameState::Game),
        |mut sky: ResMut<sky::SolarSky>,
         mut bakes: ResMut<ball::BallBakes>,
         mut survey: ResMut<survey::Survey>| {
            *sky = sky::SolarSky::default();
            *bakes = ball::BallBakes::default();
            *survey = survey::Survey::default();
        },
    );
}
