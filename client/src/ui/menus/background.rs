//! The background of the menus: the dirt texture, darkened, tiled in big crisp texels, under a
//! vignette; the main menu shows the panorama of a world instead (`panorama`).

use bevy::prelude::*;

use super::panorama::{PanoramaBackground, PanoramaTurns};
use crate::ui::assets::BACKGROUND_IMAGE_PATH;
use crate::ui::theme;

/// The size of a texel of the dirt texture, in logical pixels. Bevy measures the tiles in the
/// units of the scaled UI, so a texel covers `BACKGROUND_TEXEL_PX × UiScale` physical pixels: a
/// whole number at every scale, with no system to keep it so.
pub const BACKGROUND_TEXEL_PX: f32 = 4.0;

/// A background over the whole window: the darkened dirt, and a vignette over it. Spawn the
/// screen's content as its children.
pub fn menu_background(assets: &AssetServer) -> impl Bundle {
    (
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        ImageNode {
            image: assets.load(BACKGROUND_IMAGE_PATH),
            color: theme::dirt_tint(),
            image_mode: NodeImageMode::Tiled {
                tile_x: true,
                tile_y: true,
                stretch_value: BACKGROUND_TEXEL_PX,
            },
            ..default()
        },
        children![vignette()],
    )
}

/// A background over the whole window for the main menu: the panorama of a world (`panorama`),
/// black until it is ready, and the vignette over it. Spawn the screen's content as its children.
pub fn panorama_background() -> impl Bundle {
    (
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::BLACK),
        PanoramaBackground,
        PanoramaTurns,
        children![vignette()],
    )
}

/// The vignette, darker toward the edges of the window.
fn vignette() -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundGradient::from(RadialGradient {
            stops: vec![
                ColorStop::percent(Color::NONE, 45),
                ColorStop::percent(theme::bevel_lo().with_alpha(0.85), 100),
            ],
            ..default()
        }),
        Pickable::IGNORE,
    )
}
