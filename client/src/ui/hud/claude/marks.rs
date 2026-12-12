//! A mark on the minimap for the site of each agent at work (`crew`): a cyan diamond, held at the
//! edge of the map toward a site beyond it. Moved by its `UiTransform`, as the marks of the
//! players (`minimap::markers`), so that a site that moves on the map lays nothing out again.

use bevy::prelude::*;
use shared::claude::ThreadId;

use super::crew::{Builder, Crew};
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::minimap::markers::{dot_corner, map_offset};
use crate::ui::hud::minimap::{column_of, MinimapImage, MinimapView};
use crate::ui::settings::{InterfaceSettings, MinimapChoice};
use crate::ui::theme;

/// The side of a mark, its outline included, in logical px.
const MARK_SIZE: f32 = 7.0;

/// The mark of the site of the agent `thread` on the minimap.
#[derive(Component, Debug)]
pub struct SiteMark(pub ThreadId);

/// Puts a mark on the minimap for the site of each agent at work, and takes the others away.
#[allow(clippy::type_complexity)]
pub(super) fn place_site_marks(
    crew: Res<Crew>,
    settings: Res<InterfaceSettings>,
    image: Option<Res<MinimapImage>>,
    view: Query<Entity, With<MinimapView>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    mut marks: Query<(Entity, &SiteMark, &mut UiTransform)>,
    mut commands: Commands,
) {
    let shown = settings.minimap != MinimapChoice::Off;
    let ready = image.zip(view.single().ok()).zip(player.single().ok());
    let Some(((image, view), player)) = ready.filter(|_| shown) else {
        for (mark, ..) in &marks {
            commands.entity(mark).despawn();
        }
        return;
    };
    let (center, zoom) = (column_of(player.translation), image.blocks_per_pixel());
    let corner_of = |(lo, hi): (IVec3, IVec3)| {
        let middle = (lo.as_vec3() + hi.as_vec3() + Vec3::ONE) / 2.0;
        dot_corner(map_offset(middle, center, zoom), MARK_SIZE, true).unwrap_or_default()
    };
    for (mark, site, mut transform) in &mut marks {
        let Some(at) = crew.builder(site.0).and_then(Builder::working_site) else {
            commands.entity(mark).despawn();
            continue;
        };
        let wanted = mark_transform(corner_of(at).round());
        if *transform != wanted {
            *transform = wanted;
        }
    }
    for builder in &crew.builders {
        let Some(at) = builder.working_site() else {
            continue;
        };
        if marks.iter().any(|(_, mark, _)| mark.0 == builder.thread) {
            continue;
        }
        commands.spawn((
            SiteMark(builder.thread),
            Node {
                position_type: PositionType::Absolute,
                width: px(MARK_SIZE),
                height: px(MARK_SIZE),
                left: px(0),
                top: px(0),
                border: UiRect::all(px(1)),
                ..default()
            },
            BackgroundColor(super::builders::CLAUDE_ORANGE),
            BorderColor::all(theme::bevel_lo()),
            mark_transform(corner_of(at).round()),
            Pickable::IGNORE,
            ChildOf(view),
        ));
    }
}

/// The transform of a mark with its top-left corner at `corner`: a diamond.
fn mark_transform(corner: Vec2) -> UiTransform {
    UiTransform {
        translation: Val2::px(corner.x, corner.y),
        rotation: Rot2::degrees(45.0),
        ..UiTransform::IDENTITY
    }
}
