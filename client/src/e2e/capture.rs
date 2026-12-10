//! Pictures of the client: golden comparisons, and snapshots for a human to review.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::{
    a11y::AccessibilityNode,
    camera::RenderTarget,
    input_focus::tab_navigation::TabIndex,
    picking::PickingSettings,
    prelude::*,
    render::{
        render_resource::Extent3d,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    window::{PrimaryWindow, WindowRef, WindowResized},
};
use image::RgbImage;

use super::harness::{Harness, SCREEN, STARTUP};
use super::locator::{is_shown, Locator};
use crate::ui::golden::assert_image_matches;
use crate::ui::menus::panorama::{
    Panorama, PanoramaBackground, PanoramaMaterial, PanoramaTurns, PlainPanorama, PANORAMA_PLACES,
};
use crate::ui::menus::skins::SkinPreviewModel;
use crate::ui::widgets::focus::FocusRing;

/// The frames that capturing the screen may take.
const MAX_FRAMES: usize = 500;

/// Where the snapshot `name` of `test` is saved. The module path of the test, whose `::` are not
/// welcome in a file name, is the folder.
fn snapshot_path(test: &str, name: &str, width: u32, height: u32) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/ui-snapshots")
        .join(test.replace("::", "__"))
        .join(format!("{name}_{width}x{height}.png"))
}

/// The pixels of `shot` that `rect`, in physical pixels, covers, its edges rounded outward.
fn cut(shot: &RgbImage, rect: Rect) -> RgbImage {
    let (width, height) = shot.dimensions();
    let x0 = (rect.min.x.floor().max(0.0) as u32).min(width);
    let y0 = (rect.min.y.floor().max(0.0) as u32).min(height);
    let x1 = (rect.max.x.ceil().max(0.0) as u32).clamp(x0, width);
    let y1 = (rect.max.y.ceil().max(0.0) as u32).clamp(y0, height);
    image::imageops::crop_imm(shot, x0, y0, x1 - x0, y1 - y0).to_image()
}

/// The visible controls that Tab reaches (`TabIndex >= 0`) but that never show the focus: neither
/// they nor their parent has a `FocusRing`. A text field rings its frame, the parent of its
/// input.
fn controls_without_ring(world: &mut World) -> Vec<Entity> {
    let controls: Vec<Entity> = world
        .query::<(Entity, &TabIndex)>()
        .iter(world)
        .filter(|(_, index)| index.0 >= 0)
        .map(|(entity, _)| entity)
        .collect();
    let ringed = |entity: Entity| world.get::<FocusRing>(entity).is_some();
    controls
        .into_iter()
        .filter(|&control| is_shown(world, control))
        .filter(|&control| {
            !ringed(control)
                && !world
                    .get::<ChildOf>(control)
                    .is_some_and(|parent| ringed(parent.parent()))
        })
        .collect()
}

/// What names `entity` in a message: its role and label, or its `Name`.
fn describe(world: &World, entity: Entity) -> String {
    if let Some(node) = world.get::<AccessibilityNode>(entity) {
        return format!("{:?} {:?}", node.role(), node.label().unwrap_or_default());
    }
    world
        .get::<Name>(entity)
        .map_or_else(|| format!("{entity}"), |name| name.to_string())
}

impl Harness {
    /// Checks that every visible control Tab reaches shows the focus with a ring.
    #[track_caller]
    pub fn assert_focus_rings(&mut self) {
        let world = self.world_mut();
        let missing: Vec<String> = controls_without_ring(world)
            .into_iter()
            .map(|control| describe(world, control))
            .collect();
        assert!(missing.is_empty(), "focusable without a ring: {missing:?}");
    }

    /// The image of the screen, drawn off screen. The hover is kept as it is meanwhile: the
    /// cursor is on the window, which the cameras no longer draw into, so the picking would find
    /// nothing under it and the tooltip and the hovered slot would not be in the picture.
    pub fn screenshot(&mut self) -> RgbImage {
        let hover = self.world().resource::<PickingSettings>().is_hover_enabled;
        self.world_mut()
            .resource_mut::<PickingSettings>()
            .is_hover_enabled = false;
        self.set_camera_targets(RenderTarget::Image(self.target.clone().into()));
        self.frames(1);
        let shot = Arc::new(Mutex::new(None));
        let captured = shot.clone();
        let target = self.target.clone();
        self.world_mut().spawn(Screenshot::image(target)).observe(
            move |screenshot: On<ScreenshotCaptured>| {
                *captured.lock().unwrap() = Some(screenshot.image.clone());
            },
        );
        let mut image = None;
        for _ in 0..MAX_FRAMES {
            self.frames(1);
            image = shot.lock().unwrap().take();
            if image.is_some() {
                break;
            }
        }
        self.set_camera_targets(RenderTarget::Window(WindowRef::Primary));
        self.frames(1);
        self.world_mut()
            .resource_mut::<PickingSettings>()
            .is_hover_enabled = hover;
        image
            .expect("the screenshot was never captured")
            .try_into_dynamic()
            .unwrap()
            .to_rgb8()
    }

    /// Runs frames until every image of the UI is loaded: the buttons are only borders before.
    /// An image made at runtime, which the asset server does not know, is ready at once, as the
    /// picture of the preview of the skin screen. Meant for the menus: in game, the atlas built
    /// at runtime never counts as loaded.
    #[track_caller]
    pub fn wait_for_ui_images(&mut self) {
        self.wait_until("the images of the UI", SCREEN, |w| {
            let server = w.resource::<AssetServer>();
            let mut nodes = w.try_query::<&ImageNode>().unwrap();
            nodes.iter(w).all(|node| {
                server.get_load_states(&node.image).is_none()
                    || server.is_loaded_with_dependencies(&node.image)
            })
        });
    }

    /// Holds still what turns on the main menu, for a golden: the model of the skin faces the
    /// player, and the panorama behind looks where it starts, once it shows. A plain colour
    /// standing for the panorama (`PlainPanorama`) is still already.
    pub fn hold_the_main_menu_still(&mut self) {
        let world = self.world_mut();
        let mut models = world.query_filtered::<(Entity, &mut Transform), With<SkinPreviewModel>>();
        if let Ok((model, mut transform)) = models.single_mut(world) {
            transform.rotation = Quat::IDENTITY;
            world.entity_mut(model).remove::<SkinPreviewModel>();
        }
        let mut backgrounds =
            world.query_filtered::<Entity, (With<PanoramaBackground>, With<PanoramaTurns>)>();
        let backgrounds: Vec<Entity> = backgrounds.iter(world).collect();
        if backgrounds.is_empty() {
            return;
        }
        for background in backgrounds {
            world.entity_mut(background).remove::<PanoramaTurns>();
        }
        if world.contains_resource::<PlainPanorama>() {
            return;
        }
        let mut panorama = world.resource_mut::<Panorama>();
        panorama.yaw = PANORAMA_PLACES[panorama.place].yaw;
        self.wait_until("the panorama", STARTUP, |w| {
            let mut shown = w
                .try_query_filtered::<(), With<MaterialNode<PanoramaMaterial>>>()
                .unwrap();
            shown.iter(w).next().is_some()
        });
        // drawn with its material, and held where it starts
        self.frames(2);
    }

    /// Checks the menu screen against the golden `name`, once its images are loaded.
    #[track_caller]
    pub fn assert_screenshot(&mut self, name: &str) {
        self.wait_for_ui_images();
        let shot = self.screenshot();
        assert_image_matches(name, &shot);
    }

    /// Checks the element `locator` finds against the golden `name`: only its frame, cut from the
    /// screen, once the images of the UI are loaded. For a golden of a widget, a dialog or a
    /// panel, which must not change with what is around it (the menu behind, the size of the
    /// window).
    #[track_caller]
    pub fn assert_screenshot_of(&mut self, locator: &Locator, name: &str) {
        self.wait_for_ui_images();
        let rect = self.rect_of(locator);
        let shot = self.screenshot();
        assert_image_matches(name, &cut(&shot, rect));
    }

    /// Saves the screen as `target/ui-snapshots/<test>/<name>_<width>x<height>.png` for a human to
    /// review, when `UI_SNAPSHOTS=1`. Each test has its own folder, as tests run in parallel.
    pub fn snapshot(&mut self, name: &str) {
        if !std::env::var_os("UI_SNAPSHOTS").is_some_and(|value| value == "1") {
            return;
        }
        let shot = self.screenshot();
        let thread = std::thread::current();
        let path = snapshot_path(
            thread.name().unwrap_or("unnamed"),
            name,
            shot.width(),
            shot.height(),
        );
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        shot.save(path).unwrap();
    }

    /// Resizes the window and the screenshots, and lays the UI out again. The cameras only read the
    /// new size of a window from a `WindowResized` message, so one is sent.
    pub fn resize(&mut self, width: u32, height: u32) {
        let world = self.world_mut();
        let (entity, mut window) = world
            .query_filtered::<(Entity, &mut Window), With<PrimaryWindow>>()
            .single_mut(world)
            .unwrap();
        window.resolution.set_physical_resolution(width, height);
        // The cameras only read the new size of a window from this event
        world.write_message(WindowResized {
            window: entity,
            width: width as f32,
            height: height as f32,
        });
        let target = self.target.clone();
        self.world_mut()
            .resource_mut::<Assets<Image>>()
            .get_mut(&target)
            .unwrap()
            .resize(Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            });
        self.frames(1);
    }

    /// Points the cameras of the screen, those that render to the window or to the screenshot,
    /// at `target`. A camera that renders into an image of its own, as a portal's, keeps it.
    /// Keeps the cameras of the screen drawing into the picture of `screenshot`, which has no
    /// window to draw into: what the game takes of its screen, as a photo's shot, is then drawn.
    /// The next `screenshot` puts them back on the window.
    pub fn draw_off_screen(&mut self) {
        self.set_camera_targets(RenderTarget::Image(self.target.clone().into()));
        self.frames(1);
    }

    pub(super) fn set_camera_targets(&mut self, target: RenderTarget) {
        let screenshot = self.target.id();
        let world = self.world_mut();
        let mut cameras = world.query::<&mut RenderTarget>();
        for mut camera in cameras.iter_mut(world) {
            let of_the_screen = match &*camera {
                RenderTarget::Window(_) => true,
                RenderTarget::Image(image) => image.handle.id() == screenshot,
                _ => false,
            };
            if of_the_screen {
                *camera = target.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {

    use bevy::input_focus::tab_navigation::TabIndex;
    use bevy::prelude::*;

    use super::{controls_without_ring, cut, snapshot_path};
    use crate::e2e::harness::{Harness, Options, STARTUP};
    use crate::e2e::locator::Locator as L;
    use crate::e2e::seed::GameFolder;
    use crate::state::GameState;
    use crate::ui::menus::MenuState;
    use crate::ui::widgets::focus::FocusRing;

    #[test]
    fn a_cut_keeps_the_pixels_of_the_rectangle_rounded_outward() {
        let mut shot = image::RgbImage::new(10, 8);
        shot.put_pixel(2, 3, image::Rgb([255, 0, 0]));
        let part = cut(&shot, Rect::new(2.4, 3.0, 5.2, 6.9));
        assert_eq!(part.dimensions(), (4, 4));
        assert_eq!(part.get_pixel(0, 0).0, [255, 0, 0]);
        // a rectangle beyond the screen keeps what is on it
        assert_eq!(
            cut(&shot, Rect::new(-3.0, 6.0, 12.0, 20.0)).dimensions(),
            (10, 2)
        );
    }

    /// The one golden of the main menu with its real panorama: the only one to rewrite when the
    /// panorama changes. The others show a plain colour behind the menus (`PlainPanorama`). The
    /// client starts on it, and a click after a screenshot still reaches its button.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_main_menu_matches_its_golden() {
        let options = Options {
            real_panorama: true,
            ..Options::default()
        };
        let mut h = Harness::start(GameFolder::new(), options);
        h.wait_until("the main menu", STARTUP, |w| {
            *w.resource::<State<MenuState>>().get() == MenuState::Main
        });
        assert_eq!(h.game_state(), GameState::Menu);
        // the settings are only written when the player changes them
        assert!(!h.folder().join("keybindings.ron").exists());
        h.wait_for(&L::text("Multiplayer"), STARTUP);
        h.hold_the_main_menu_still();
        h.assert_screenshot("menu_main");

        h.click(&L::text("Multiplayer"));
        assert_eq!(h.menu_state(), MenuState::Multi);
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn resizing_lays_the_menu_out_again() {
        let mut h = Harness::new();
        h.wait_for(&L::text("Quit game"), STARTUP);
        h.resize(800, 600);
        let quit = h.center_of(&L::text("Quit game"));
        // in the right half of the column in the middle, inside the window
        assert!((400.0..800.0).contains(&quit.x), "Quit game is at {quit}");
        assert!((0.0..600.0).contains(&quit.y), "Quit game is at {quit}");
        assert_eq!(h.screenshot().dimensions(), (800, 600));
    }

    #[test]
    fn a_control_tab_reaches_that_never_shows_the_focus_is_found() {
        let shown = || {
            (
                Node::default(),
                ComputedNode {
                    size: Vec2::splat(10.0),
                    ..default()
                },
                InheritedVisibility::VISIBLE,
            )
        };
        let mut world = World::new();
        world.spawn((shown(), TabIndex(0), FocusRing));
        // a text field rings its frame, the parent of its input
        let frame = world.spawn((shown(), FocusRing)).id();
        world.spawn((shown(), TabIndex(0), ChildOf(frame)));
        // out of the tab order, or hidden
        world.spawn((shown(), TabIndex(-1)));
        world.spawn((Node::default(), TabIndex(0), InheritedVisibility::HIDDEN));
        let bare = world.spawn((shown(), TabIndex(0))).id();
        assert_eq!(controls_without_ring(&mut world), vec![bare]);
    }

    #[test]
    fn a_snapshot_is_saved_in_the_folder_of_its_test() {
        let path = snapshot_path("e2e::menu::a_test", "main", 800, 600);
        assert!(path.ends_with("ui-snapshots/e2e__menu__a_test/main_800x600.png"));
    }
}
