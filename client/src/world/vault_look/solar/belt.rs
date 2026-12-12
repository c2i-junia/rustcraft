//! The ring of asteroids around the Earth from afar (`Solar::belt`): thousands of specks and
//! clouds of dust, one mesh made once, each a square turned to the camera by `belt.wgsl`, at its
//! place of space. Near the camera the specks fade out: the true rocks are there, in the chunks.

use std::f32::consts::TAU;
use std::sync::Arc;

use bevy::asset::{embedded_path, RenderAssetUsages};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use shared::world::solar::{Belt, Solar};

use super::sky::SolarSky;
use crate::shader_assets::embedded_shader;
use crate::state::GameState;
use crate::world::celestial::smoothstep;
use crate::world::overcast::Overcast;
use crate::world::solar::SolarSight;
use crate::world::vault_look::far_bodies::draw;
use crate::world::weather::ClientWeather;

/// How many specks and clouds of dust the ring has, and their sizes in blocks.
const SPECKS: u64 = 9000;
const SPECK_SIZES: (f32, f32) = (2., 13.);
const CLOUDS: u64 = 1400;
const CLOUD_SIZES: (f32, f32) = (140., 340.);

/// `BeltParams` in `belt.wgsl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct BeltParams {
    /// The middle of the Earth in the map, as the camera sees it, and its radius.
    pub centre: Vec4,
    /// Toward the sun, and how bright the ring is drawn.
    pub sun: Vec4,
    /// The turn of the directions of space in the map.
    pub turn: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct BeltMaterial {
    #[uniform(100)]
    pub params: BeltParams,
}

impl Material for BeltMaterial {
    fn vertex_shader() -> ShaderRef {
        embedded_shader(embedded_path!("belt.wgsl"))
    }

    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("belt.wgsl"))
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    /// After the sun and the stars, before the clouds and the horizon of the world.
    fn depth_bias(&self) -> f32 {
        -2e6
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_1.at_shader_location(2),
        ])?];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// The specks of `belt`, from the middle of the Earth: each four vertices at its middle, the
/// corner of each in the first UV, its size and how bright it is in the second, below 0 for the
/// dust.
pub fn belt_mesh(belt: &Belt) -> Mesh {
    let across = belt.axis.any_orthonormal_vector();
    let along = belt.axis.cross(across);
    let count = (SPECKS + CLOUDS) as usize;
    let mut positions = Vec::with_capacity(count * 4);
    let mut corners = Vec::with_capacity(count * 4);
    let mut looks = Vec::with_capacity(count * 4);
    let mut indices = Vec::with_capacity(count * 6);
    for index in 0..SPECKS + CLOUDS {
        let next = |k: u64| draw(0xBE17, index * 8 + k);
        let dust = index >= SPECKS;
        // denser in the middle of the ring, as a sum of two draws is
        let between = |a: f32, b: f32, at: f32| a + (b - a) * at;
        let out = between(belt.inner, belt.outer, (next(0) + next(1)) / 2.);
        let aside = belt.half_width * (next(2) + next(3) - 1.);
        // the specks in swarms
        let turn = next(4) + 0.02 * (next(5) * TAU * 3.).sin();
        let (sin, cos) = (turn * TAU).sin_cos();
        let at = (across * cos + along * sin) * out + belt.axis * aside;
        let t = next(6);
        let (size, bright) = if dust {
            (between(CLOUD_SIZES.0, CLOUD_SIZES.1, t), -1.)
        } else {
            let size = between(SPECK_SIZES.0, SPECK_SIZES.1, t * t * t * t);
            (size, 0.4 + 0.6 * next(7))
        };
        let first = positions.len() as u32;
        for corner in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
            positions.push(at.to_array());
            corners.push(corner);
            looks.push([size, bright]);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, looks)
    .with_inserted_indices(Indices::U32(indices))
}

/// The ring of a system, drawn.
#[derive(Component)]
pub struct FarBelt(Arc<Solar>);

/// Draws the ring of the system where it is as the camera sees it: whole from space, faint in
/// the night of the Earth, unseen through the air of its day.
pub fn belt_system(
    (sight, sky): (Res<SolarSight>, Res<SolarSky>),
    weather: Option<Res<ClientWeather>>,
    mut belts: Query<(
        Entity,
        &FarBelt,
        &MeshMaterial3d<BeltMaterial>,
        &mut Visibility,
    )>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BeltMaterial>>,
    mut commands: Commands,
) {
    let system = sight.0.as_ref().zip(sky.0.as_ref());
    let Some((sight, sky, belt)) =
        system.and_then(|(sight, sky)| Some((sight, sky, sight.solar.belt.as_ref()?)))
    else {
        for (entity, ..) in &belts {
            commands.entity(entity).despawn();
        }
        return;
    };
    let night = 0.5 * (1. - smoothstep(-0.25, 0., sky.height));
    let clear = Overcast::current(weather.as_deref()).celestial_visibility();
    let visible = night.lerp(1., sky.open) * clear.lerp(1., sky.open) * (1. - sky.dust);
    let params = BeltParams {
        centre: sight.earth().extend(sight.solar.earth),
        sun: sky.sun.extend(visible),
        turn: sky.turn.into(),
    };
    let Ok((entity, drawn, handle, mut shown)) = belts.single_mut() else {
        commands.spawn((
            FarBelt(sight.solar.clone()),
            Mesh3d(meshes.add(belt_mesh(belt))),
            MeshMaterial3d(materials.add(BeltMaterial { params })),
            Transform::default(),
            Visibility::Inherited,
            NotShadowCaster,
            NotShadowReceiver,
            NoFrustumCulling,
            DespawnOnExit(GameState::Game),
        ));
        return;
    };
    if !Arc::ptr_eq(&drawn.0, &sight.solar) {
        commands.entity(entity).despawn();
        return;
    }
    shown.set_if_neq(if visible > 0. {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if materials
        .get(handle)
        .is_some_and(|material| material.params != params)
    {
        if let Some(mut material) = materials.get_mut(handle) {
            material.params = params;
        }
    }
}
