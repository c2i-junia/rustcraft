//! The render scale (`GraphicsSettings::render_scale`): below 100 %, the player's camera draws
//! the world into an image smaller than the window, which a second camera stretches over the
//! window before it draws the interface over it at the window's own resolution. Every pass of the
//! world, from the faces of the chunks to the shaders' effects, then shades that many fewer
//! pixels: at 75 %, 56 % of them. At 100 % the player's camera draws into the window itself, as
//! it always did, and there is no second camera.
//!
//! The image takes the place of the window for the player's camera: what reads the camera's
//! viewport to place something on the screen scales it to the window (`to_window`).

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::window::PrimaryWindow;

use crate::camera::CameraController;
use crate::state::GameState;
use crate::world::GraphicsSettings;

/// The layer of the picture the stretching camera shows, which no other camera draws.
pub const SCALED_VIEW_LAYER: usize = 31;

/// The camera that stretches the picture of the world over the window, and draws the interface.
#[derive(Component)]
pub struct ScaledViewCamera;

/// The picture of the world, stretched over the window.
#[derive(Component)]
struct ScaledViewPicture;

/// The image the player's camera draws into while the render scale is below 100 %, and its
/// size in pixels.
#[derive(Resource)]
pub struct ScaledView {
    pub image: Handle<Image>,
    pub size: UVec2,
}

pub fn render_scale_plugin(app: &mut App) {
    // Under the loading card too: the terrain is drawn there with the pipelines of the game,
    // and the interface moves to the stretching camera before the game, not in its first frame
    app.add_systems(
        PostUpdate,
        apply_render_scale
            .before(bevy::camera::CameraUpdateSystems)
            .run_if(in_state(GameState::Game).or_else(in_state(GameState::PreGameLoading))),
    )
    .add_systems(OnExit(GameState::Game), forget_the_scaled_view)
    .add_systems(
        OnTransition {
            exited: GameState::PreGameLoading,
            entered: GameState::Menu,
        },
        |stretching: Query<Entity, With<ScaledViewCamera>>,
         pictures: Query<(Entity, &mut Sprite), With<ScaledViewPicture>>,
         mut commands: Commands| forget(&stretching, &pictures, &mut commands),
    );
}

/// The size of the picture of the world for a window of `window` pixels at `percent`, or `None`
/// at 100 %, where the camera draws into the window.
pub fn scaled_size(window: UVec2, percent: u32) -> Option<UVec2> {
    (percent < 100).then(|| {
        (window.as_vec2() * percent as f32 / 100.)
            .round()
            .as_uvec2()
            .max(UVec2::ONE)
    })
}

/// An image the player's camera can draw into, `size` pixels, stretched with smoothing.
pub(crate) fn view_image(size: UVec2) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage =
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

/// Points the player's camera at the image of the render scale, or back at the window, as the
/// setting and the size of the window say, with the camera that stretches the image over the
/// window made or removed along.
///
/// Bevy's `camera_system` does not see a camera's target change: it reads the size of the target
/// again only when the window, the image or the projection changes. The projection is marked
/// changed with the target, or the camera, back in the window, would keep the size of the image,
/// and the interface be laid out over it.
#[allow(clippy::too_many_arguments)]
fn apply_render_scale(
    graphics: Res<GraphicsSettings>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut players: Query<
        (&mut RenderTarget, &mut Projection),
        (With<Camera3d>, With<CameraController>),
    >,
    stretching: Query<Entity, With<ScaledViewCamera>>,
    mut pictures: Query<(Entity, &mut Sprite), With<ScaledViewPicture>>,
    view: Option<ResMut<ScaledView>>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let wanted = scaled_size(window.physical_size(), graphics.render_scale);
    let Some(size) = wanted else {
        if view.is_some() {
            for (mut target, mut projection) in &mut players {
                *target = RenderTarget::Window(bevy::window::WindowRef::Primary);
                projection.set_changed();
            }
            forget(&stretching, &pictures, &mut commands);
        }
        return;
    };
    let window_size = Vec2::new(window.width(), window.height());
    let image = match view {
        Some(view) if view.size == size => view.image.clone(),
        _ => {
            let image = images.add(view_image(size));
            commands.insert_resource(ScaledView {
                image: image.clone(),
                size,
            });
            image
        }
    };
    for (mut target, mut projection) in &mut players {
        let drawn = matches!(&*target, RenderTarget::Image(at) if at.handle == image);
        if !drawn {
            *target = RenderTarget::Image(image.clone().into());
            projection.set_changed();
        }
    }
    if stretching.is_empty() {
        commands.spawn((
            ScaledViewCamera,
            Camera2d,
            // After every camera of the world, into the window
            Camera {
                order: 10,
                clear_color: ClearColorConfig::Custom(Color::BLACK),
                ..default()
            },
            Msaa::Off,
            RenderLayers::layer(SCALED_VIEW_LAYER),
            DespawnOnExit(GameState::Game),
        ));
    }
    match pictures.single_mut() {
        Ok((_, mut sprite)) => {
            if sprite.image != image || sprite.custom_size != Some(window_size) {
                sprite.image = image;
                sprite.custom_size = Some(window_size);
            }
        }
        Err(_) => {
            commands.spawn((
                ScaledViewPicture,
                Sprite {
                    image,
                    custom_size: Some(window_size),
                    ..default()
                },
                RenderLayers::layer(SCALED_VIEW_LAYER),
                DespawnOnExit(GameState::Game),
            ));
        }
    }
}

/// Removes the stretching camera and its picture, and the image.
fn forget(
    stretching: &Query<Entity, With<ScaledViewCamera>>,
    pictures: &Query<(Entity, &mut Sprite), With<ScaledViewPicture>>,
    commands: &mut Commands,
) {
    for entity in stretching
        .iter()
        .chain(pictures.iter().map(|(entity, _)| entity))
    {
        commands.entity(entity).despawn();
    }
    commands.remove_resource::<ScaledView>();
}

fn forget_the_scaled_view(mut commands: Commands) {
    commands.remove_resource::<ScaledView>();
}

/// A point in the viewport of a camera whose viewport is `viewport` logical pixels, in the
/// window of `window` logical pixels: the same point when the camera draws into the window, the
/// point stretched with the picture when it draws into the image of the render scale.
pub fn to_window(point: Vec2, viewport: Vec2, window: Vec2) -> Vec2 {
    if viewport.x <= 0. || viewport.y <= 0. {
        return point;
    }
    point * window / viewport
}

/// A point of the window of `window` logical pixels in the viewport of a camera whose viewport
/// is `viewport` logical pixels: the inverse of `to_window`, for what is aimed or drawn at a
/// point of the window (the crosshair, the ring of the spells).
pub fn from_window(point: Vec2, window: Vec2, viewport: Vec2) -> Vec2 {
    if window.x <= 0. || window.y <= 0. {
        return point;
    }
    point * viewport / window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_of_the_window_goes_to_the_viewport_and_back() {
        let window = Vec2::new(1920., 1080.);
        let viewport = Vec2::new(1536., 864.);
        let middle = from_window(window / 2., window, viewport);
        assert_eq!(middle, viewport / 2.);
        let point = Vec2::new(1000., 300.);
        let back = to_window(from_window(point, window, viewport), viewport, window);
        assert!(back.distance(point) < 1e-3);
    }

    #[test]
    fn the_picture_is_the_share_of_the_window_the_scale_says() {
        assert_eq!(scaled_size(UVec2::new(2256, 1422), 100), None);
        assert_eq!(
            scaled_size(UVec2::new(2256, 1422), 75),
            Some(UVec2::new(1692, 1067))
        );
        assert_eq!(
            scaled_size(UVec2::new(2256, 1422), 50),
            Some(UVec2::new(1128, 711))
        );
        assert_eq!(scaled_size(UVec2::new(1, 1), 50), Some(UVec2::ONE));
    }

    #[test]
    fn a_point_of_the_picture_is_stretched_to_the_window() {
        let window = Vec2::new(1504., 948.);
        assert_eq!(
            to_window(Vec2::new(10., 20.), window, window),
            Vec2::new(10., 20.)
        );
        assert_eq!(
            to_window(Vec2::new(376., 237.), window / 2., window),
            Vec2::new(752., 474.)
        );
    }

    /// The player's camera draws into the image below 100 %, with a camera stretching it over
    /// the window, and into the window again at 100 %, the stretching camera gone.
    #[test]
    fn the_camera_draws_into_the_image_below_100_and_into_the_window_at_100() {
        use bevy::state::app::StatesPlugin;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Image>()
            .insert_state(GameState::Game)
            .insert_resource(GraphicsSettings {
                render_scale: 50,
                ..default()
            })
            .add_plugins(render_scale_plugin);
        let mut window = Window::default();
        window.resolution.set_physical_resolution(800, 600);
        app.world_mut().spawn((window, PrimaryWindow));
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                CameraController::default(),
                RenderTarget::Window(bevy::window::WindowRef::Primary),
            ))
            .id();
        app.update();
        let view = app.world().resource::<ScaledView>();
        assert_eq!(view.size, UVec2::new(400, 300));
        let image = view.image.clone();
        assert!(matches!(
            app.world().get::<RenderTarget>(camera),
            Some(RenderTarget::Image(at)) if at.handle == image
        ));
        let stretching = |app: &mut App| {
            app.world_mut()
                .query_filtered::<(), With<ScaledViewCamera>>()
                .iter(app.world())
                .count()
        };
        assert_eq!(stretching(&mut app), 1);
        app.update();
        assert_eq!(stretching(&mut app), 1, "one stretching camera only");

        app.world_mut()
            .resource_mut::<GraphicsSettings>()
            .render_scale = 100;
        app.update();
        assert!(matches!(
            app.world().get::<RenderTarget>(camera),
            Some(RenderTarget::Window(_))
        ));
        assert_eq!(stretching(&mut app), 0);
        assert!(app.world().get_resource::<ScaledView>().is_none());
    }

    /// Bevy lays the interface out over the size the camera holds for its target: the window's
    /// again as soon as the camera draws into it again, though the window did not change.
    #[test]
    fn the_camera_takes_the_size_of_its_new_target_in_the_same_frame() {
        use bevy::camera::CameraUpdateSystems;
        use bevy::render::{camera::camera_system, texture::ManualTextureViews};
        use bevy::state::app::StatesPlugin;
        use bevy::window::{WindowCreated, WindowResized, WindowScaleFactorChanged};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<ManualTextureViews>()
            .add_message::<WindowCreated>()
            .add_message::<WindowResized>()
            .add_message::<WindowScaleFactorChanged>()
            .insert_state(GameState::Game)
            .insert_resource(GraphicsSettings {
                render_scale: 100,
                ..default()
            })
            .add_plugins(render_scale_plugin)
            .add_systems(PostUpdate, camera_system.in_set(CameraUpdateSystems));
        let mut window = Window::default();
        window.resolution.set_physical_resolution(800, 600);
        app.world_mut().spawn((window, PrimaryWindow));
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), CameraController::default()))
            .id();
        app.update();
        for (render_scale, size) in [
            (100, UVec2::new(800, 600)),
            (50, UVec2::new(400, 300)),
            (75, UVec2::new(600, 450)),
            (100, UVec2::new(800, 600)),
        ] {
            app.world_mut()
                .resource_mut::<GraphicsSettings>()
                .render_scale = render_scale;
            app.update();
            let seen = app.world().get::<Camera>(camera).unwrap();
            assert_eq!(seen.physical_target_size(), Some(size), "{render_scale} %");
        }
    }
}
