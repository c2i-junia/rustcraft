//! The panorama behind the main menu (#209, #231): Le Brasier, the lobby of the official network,
//! seen all around from one point, blurred, turning slowly, as on Minecraft's title screen. It is
//! no world drawn live but six pictures taken from the game (`e2e::panorama`,
//! `tools/dev/panorama.sh`), the faces of a cubemap that the background of the main menu samples in
//! a shader of the UI (`panorama.wgsl`): one texture read a pixel, no camera of its own, and
//! nothing to generate at launch. The faces are read when the main menu opens, put together once
//! into the cubemap, and forgotten with it when the menus are left.

use bevy::asset::{embedded_path, RenderAssetUsages};
use bevy::image::{ImageLoaderSettings, ImageSampler};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureViewDescriptor,
    TextureViewDimension,
};
use bevy::shader::ShaderRef;

use super::MenuState;
use crate::shader_assets::{embed_shader, embedded_shader};
use crate::state::GameState;

/// The folder of the faces, `<name>.png` each.
pub const PANORAMA_FOLDER: &str = "./graphics/panorama";
/// The faces of the cubemap in the order of its layers, each with the direction the camera that
/// took it looked to and the up of that camera. The layers go +X, -X, +Y, -Y, +Z, -Z, but the
/// cube is sampled with z negated, as Bevy's skybox does: its +Z layer is the north, -Z.
pub const PANORAMA_FACES: [(&str, Vec3, Vec3); 6] = [
    ("east", Vec3::X, Vec3::Y),
    ("west", Vec3::NEG_X, Vec3::Y),
    ("up", Vec3::Y, Vec3::Z),
    ("down", Vec3::NEG_Y, Vec3::NEG_Z),
    ("north", Vec3::NEG_Z, Vec3::Y),
    ("south", Vec3::Z, Vec3::Y),
];

/// How fast the panorama turns, in radians a second: a turn in two minutes and a half.
const TURN_SPEED: f32 = std::f32::consts::TAU / 150.0;
/// How far the view looks down, in radians.
const PITCH: f32 = -0.12;
/// The vertical field of view.
const FOV: f32 = 70.0_f32.to_radians();
/// How bright the panorama shows, in the sRGB scale: darkened, so that the menu reads over it,
/// white text over the clouds of the bright morning sky of Le Brasier (#231) as well.
pub const PANORAMA_BRIGHTNESS: f32 = 0.55;

/// The faces being read, then the material that shows the cubemap made of them, and how far the
/// panorama turned: it goes on from there when the main menu shows again.
#[derive(Resource, Default)]
pub struct Panorama {
    faces: Vec<Handle<Image>>,
    material: Option<Handle<PanoramaMaterial>>,
    pub yaw: f32,
}

/// A plain colour in place of the panorama, for the pictures of the tests: a test that shows the
/// main menu, or a dialog over it, is about the menu, and its golden must not change with the
/// pictures of the panorama. With it, the faces are never read and the background of the main menu
/// is this colour. The game never has it; the e2e harness gives it to every client but those that
/// look at the panorama itself (`Options::real_panorama`).
#[derive(Resource, Clone, Copy)]
pub struct PlainPanorama(pub Color);

impl Default for PlainPanorama {
    fn default() -> Self {
        // a slate blue, neither black nor the dirt of the other menus
        Self(Color::srgb_u8(0x3a, 0x4a, 0x5c))
    }
}

/// The node that shows the panorama, once its cubemap is made.
#[derive(Component)]
pub struct PanoramaBackground;

/// Turns the panorama of its node; taken off to hold it still.
#[derive(Component)]
pub struct PanoramaTurns;

/// The view of the cubemap of the panorama.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct PanoramaMaterial {
    #[uniform(0)]
    settings: PanoramaSettings,
    #[texture(1, dimension = "cube")]
    #[sampler(2)]
    cubemap: Handle<Image>,
}

#[derive(ShaderType, Clone, Copy)]
struct PanoramaSettings {
    yaw: f32,
    pitch: f32,
    tan_half_fov: f32,
    brightness: f32,
}

impl UiMaterial for PanoramaMaterial {
    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("panorama.wgsl"))
    }
}

pub fn panorama_plugin(app: &mut App) {
    embed_shader!(app, "panorama.wgsl");
    app.add_plugins(UiMaterialPlugin::<PanoramaMaterial>::default())
        .init_resource::<Panorama>()
        .add_systems(OnEnter(MenuState::Main), read_the_faces)
        .add_systems(
            Update,
            (build_the_cubemap, show_the_panorama, turn_the_panorama)
                .chain()
                .run_if(in_state(GameState::Menu)),
        )
        .add_systems(
            Update,
            paint_the_plain_panorama.run_if(resource_exists::<PlainPanorama>),
        )
        .add_systems(OnExit(GameState::Menu), forget_the_panorama);
}

/// Starts reading the faces, unless the cubemap is made or a plain colour stands for it.
fn read_the_faces(
    assets: Res<AssetServer>,
    mut panorama: ResMut<Panorama>,
    plain: Option<Res<PlainPanorama>>,
) {
    if plain.is_some() || panorama.material.is_some() || !panorama.faces.is_empty() {
        return;
    }
    panorama.faces = PANORAMA_FACES
        .iter()
        .map(|(name, _, _)| {
            // read on the CPU only: the cubemap goes to the GPU, not the faces
            assets
                .load_builder()
                .with_settings(|settings: &mut ImageLoaderSettings| {
                    settings.asset_usage = RenderAssetUsages::MAIN_WORLD;
                })
                .load(format!("{PANORAMA_FOLDER}/{name}.png"))
        })
        .collect();
}

/// Makes the cubemap once its six faces are read, and the material that shows it.
fn build_the_cubemap(
    mut panorama: ResMut<Panorama>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PanoramaMaterial>>,
) {
    if panorama.material.is_some() || panorama.faces.is_empty() {
        return;
    }
    let faces: Option<Vec<&Image>> = panorama.faces.iter().map(|face| images.get(face)).collect();
    let Some(faces) = faces else {
        return;
    };
    let first = faces[0].texture_descriptor.clone();
    let alike = faces.iter().all(|face| {
        face.texture_descriptor.size == first.size
            && face.texture_descriptor.format == first.format
            && face.data.is_some()
    });
    if !alike || first.size.width != first.size.height {
        error!("The faces of the panorama are not squares of one size and format");
        panorama.faces.clear();
        return;
    }
    let data = faces
        .iter()
        .flat_map(|face| face.data.as_deref().unwrap_or_default())
        .copied()
        .collect();
    let mut cubemap = Image::new(
        Extent3d {
            depth_or_array_layers: 6,
            ..first.size
        },
        TextureDimension::D2,
        data,
        first.format,
        RenderAssetUsages::RENDER_WORLD,
    );
    cubemap.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    cubemap.sampler = ImageSampler::linear();
    // the shader works in linear colours
    let brightness = Color::srgb(
        PANORAMA_BRIGHTNESS,
        PANORAMA_BRIGHTNESS,
        PANORAMA_BRIGHTNESS,
    )
    .to_linear()
    .red;
    panorama.material = Some(materials.add(PanoramaMaterial {
        settings: PanoramaSettings {
            yaw: panorama.yaw,
            pitch: PITCH,
            tan_half_fov: (FOV / 2.0).tan(),
            brightness,
        },
        cubemap: images.add(cubemap),
    }));
    panorama.faces.clear();
}

/// Gives the material of the panorama to the background that waits for it.
fn show_the_panorama(
    panorama: Res<Panorama>,
    backgrounds: Query<
        Entity,
        (
            With<PanoramaBackground>,
            Without<MaterialNode<PanoramaMaterial>>,
        ),
    >,
    mut commands: Commands,
) {
    let Some(material) = &panorama.material else {
        return;
    };
    for background in &backgrounds {
        commands
            .entity(background)
            .insert(MaterialNode(material.clone()));
    }
}

/// Paints the background of the main menu with the plain colour that stands for the panorama.
fn paint_the_plain_panorama(
    plain: Res<PlainPanorama>,
    mut backgrounds: Query<&mut BackgroundColor, Added<PanoramaBackground>>,
) {
    for mut background in &mut backgrounds {
        background.0 = plain.0;
    }
}

/// Turns the panorama about the vertical while a background turns it.
fn turn_the_panorama(
    time: Res<Time>,
    mut panorama: ResMut<Panorama>,
    turning: Query<(), (With<PanoramaBackground>, With<PanoramaTurns>)>,
    mut materials: ResMut<Assets<PanoramaMaterial>>,
) {
    if !turning.is_empty() {
        panorama.yaw = (panorama.yaw + TURN_SPEED * time.delta_secs()) % std::f32::consts::TAU;
    }
    let Some(material) = &panorama.material else {
        return;
    };
    if materials
        .get(material)
        .is_some_and(|material| material.settings.yaw != panorama.yaw)
    {
        if let Some(mut material) = materials.get_mut(material) {
            material.settings.yaw = panorama.yaw;
        }
    }
}

/// Lets go of the faces and the cubemap when the menus are left: they are made again on coming
/// back.
fn forget_the_panorama(mut panorama: ResMut<Panorama>) {
    panorama.faces.clear();
    panorama.material = None;
}
