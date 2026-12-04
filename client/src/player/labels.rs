use bevy::prelude::*;
use shared::players::ViewMode;

use bevy::window::PrimaryWindow;

use crate::camera::CameraController;
use crate::world::rendering::render_scale::to_window;

use super::cosmetics::{colour, PlayerLooks};
use super::figures::NearLabel;
use super::ghost::GhostLabel;
use super::PLAYER_LABEL_FONT_SIZE;
use crate::i18n::tr;
use crate::ui::menus::profile::{level_label, PlayerLevels};
use rustcraft_protocol::cosmetics::cosmetic_of;
use shared::players::Player;

#[derive(Component, Debug)]
pub struct PlayerLabel {
    pub entity: Entity,
    pub name: String,
}

pub fn player_labels_system(
    camera: Single<(&Camera, &GlobalTransform), With<CameraController>>,
    mut labels: Query<(
        &mut Node,
        &mut Visibility,
        &PlayerLabel,
        Has<GhostLabel>,
        Option<&NearLabel>,
        Option<&ComputedNode>,
        Option<&Children>,
    )>,
    texts: Query<&Text>,
    labeled: Query<&GlobalTransform>,
    view: Res<ViewMode>,
    ui_scale: Res<UiScale>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let (camera, camera_global_transform) = camera.into_inner();
    // The camera may draw into the smaller picture of the render scale
    let viewport = camera.logical_viewport_size().unwrap_or_default();
    let window = windows.single().map_or(viewport, |window| {
        Vec2::new(window.width(), window.height())
    });

    // Of the statues', the one whose body is looked at most nearly reads, alone
    let offset = Vec3::new(0.0, 1.2, 0.0);
    let read = labels
        .iter()
        .filter_map(|(_, _, label, _, near, _, _)| {
            let at = labeled.get(label.entity).ok()?.translation();
            Some((label.entity, near?.looked(camera_global_transform, at)?))
        })
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(statue, _)| statue);

    // The labels are written only when they change, as a write marks them changed for the frame
    for (mut node, mut vis, label, ghost, near, computed, children) in &mut labels {
        // a ghost's shows in first person too: it is never the player's own
        if *view == ViewMode::FirstPerson && !ghost {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let Ok(entity) = labeled.get(label.entity) else {
            warn!("Entity not found: {:?}", label);
            continue;
        };
        // above the head, along the up of a player's gravity (`BodyTurn`)
        let world_position = entity.translation() + entity.rotation() * offset;
        if near.is_some() && read != Some(label.entity) {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }

        // A player behind the camera has no place on screen
        let Ok(viewport_position) =
            camera.world_to_viewport(camera_global_transform, world_position)
        else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let viewport_position = to_window(viewport_position, viewport, window);
        vis.set_if_neq(Visibility::Visible);
        // The logic for centering the label is clearly not sound but kinda works, should be improved
        // the text shown, the level before the name on the official network
        let shown = children
            .and_then(|children| children.iter().find_map(|child| texts.get(child).ok()))
            .map_or(label.name.len(), |text| text.0.chars().count());
        let name_px_size = PLAYER_LABEL_FONT_SIZE * shown as f32;
        // `Val::Px` is multiplied by the UI scale: the viewport position is divided by it
        let top = Val::Px(viewport_position.y / ui_scale.0);
        let left = match (near, computed) {
            // a statue's, of two lines, centred on its width as laid out
            (Some(_), Some(computed)) => Val::Px(
                viewport_position.x / ui_scale.0
                    - computed.size().x * computed.inverse_scale_factor() / 2.0,
            ),
            _ => Val::Px((viewport_position.x - (name_px_size / 4.0)) / ui_scale.0),
        };
        if node.top != top || node.left != left {
            node.top = top;
            node.left = left;
        }
    }
}

/// The line of the title a player wears under its name (`PlayerLooks`), a span of the label's
/// text.
#[derive(Component)]
pub struct TitleSpan;

/// Writes the title each player of the official network wears under its name, in its colour,
/// or none.
pub fn label_titles_system(
    looks: Res<PlayerLooks>,
    labels: Query<(&PlayerLabel, &Children), Without<GhostLabel>>,
    players: Query<&Player>,
    texts: Query<(&TextFont, Option<&Children>), With<Text>>,
    mut spans: Query<(&mut TextSpan, &mut TextColor), With<TitleSpan>>,
    mut commands: Commands,
) {
    for (label, children) in &labels {
        let title = players
            .get(label.entity)
            .ok()
            .and_then(|player| looks.0.get(&player.id))
            .and_then(|look| cosmetic_of(look.title.as_deref()?));
        for &child in children {
            let Ok((font, spanned)) = texts.get(child) else {
                continue;
            };
            let (line, tint) = match title {
                Some(title) => (
                    format!("\n{}", tr(&format!("cosmetic.{}", title.id))),
                    colour(title.colours[0]),
                ),
                None => (String::new(), Color::WHITE),
            };
            let span = spanned
                .into_iter()
                .flatten()
                .find(|&&span| spans.contains(span));
            match span {
                Some(&span) => {
                    let Ok((mut text, mut colour)) = spans.get_mut(span) else {
                        continue;
                    };
                    if text.0 != line {
                        text.0 = line;
                    }
                    colour.set_if_neq(TextColor(tint));
                }
                None if !line.is_empty() => {
                    commands.spawn((
                        TitleSpan,
                        TextSpan::new(line),
                        TextFont {
                            font_size: font.font_size * 0.8,
                            ..font.clone()
                        },
                        TextColor(tint),
                        ChildOf(child),
                    ));
                }
                None => {}
            }
        }
    }
}

/// Writes the Braise level of each player of the official network before its name
/// (`PlayerLevels`); a ghost's label stays as it is.
pub fn label_levels_system(
    levels: Res<PlayerLevels>,
    labels: Query<(&PlayerLabel, &Children), Without<GhostLabel>>,
    players: Query<&Player>,
    mut texts: Query<&mut Text>,
) {
    for (label, children) in &labels {
        let Ok(player) = players.get(label.entity) else {
            continue;
        };
        let shown = match levels.0.get(&player.id) {
            Some(&level) => format!("{} {}", level_label(level), label.name),
            None => label.name.clone(),
        };
        for &child in children {
            if let Ok(mut text) = texts.get_mut(child) {
                if text.0 != shown {
                    text.0.clone_from(&shown);
                }
            }
        }
    }
}
