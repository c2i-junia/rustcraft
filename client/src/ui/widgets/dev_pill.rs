//! The developer pill: a striped amber "DEV" tag followed by small buttons, in the top-left corner
//! of a screen, for the tools of those who build the game. It only exists in the developer mode
//! (`ui::settings::developer_mode`): a screen spawns it when the mode is on, and the pills that
//! show go away when the mode is turned off.

use bevy::{
    input_focus::tab_navigation::TabIndex, picking::hover::Hovered, prelude::*,
    ui_widgets::Button as UiButton,
};

use super::button::{ButtonVariant, ThemedButton};
use super::focus::FocusRing;
use super::raised_bevel;
use crate::i18n::tr;
use crate::ui::settings::{developer_mode, InterfaceSettings};
use crate::ui::theme;

/// The root of a developer pill.
#[derive(Component)]
pub struct DevPill;

/// The text of the tag.
pub const DEV_TAG: &str = "dev.tag";

/// How far the pill is from the corner, as the Friends button is from its own.
const CORNER: f32 = 8.0;
/// The height of the tag and of the buttons of the pill.
const PILL_HEIGHT: f32 = 32.0;
/// How wide each stripe of the tag is, along its slant.
const STRIPE_WIDTH: f32 = 8.0;
/// How far the dark stripes go from amber to its dark shade.
const DARK_STRIPE: f32 = 0.3;
/// How many stripes the gradient of the tag holds: enough for the longest tag.
const STRIPES: usize = 24;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        remove_the_pills
            .run_if(resource_changed::<InterfaceSettings>.and_then(not(developer_mode))),
    );
}

/// The pills that show go away with the developer mode.
fn remove_the_pills(pills: Query<Entity, With<DevPill>>, mut commands: Commands) {
    for pill in &pills {
        commands.entity(pill).despawn();
    }
}

/// The stripes of the tag: amber and its dark shade in turn, slanted.
fn stripes() -> BackgroundGradient {
    let stops = (0..STRIPES)
        .flat_map(|stripe| {
            // close enough shades for the tag to read over them
            let color = if stripe % 2 == 0 {
                theme::accent()
            } else {
                theme::accent().mix(&theme::accent_lo(), DARK_STRIPE)
            };
            let start = stripe as f32 * STRIPE_WIDTH;
            [
                ColorStop::px(color, start),
                ColorStop::px(color, start + STRIPE_WIDTH),
            ]
        })
        .collect();
    BackgroundGradient::from(LinearGradient::to_bottom_right(stops))
}

/// Spawns a developer pill in the top-left corner of `parent`, with a small button per label of
/// `labels`, and returns the buttons in that order: the caller gives each its marker or observes
/// `On<Activate>` on it. Call it only while the developer mode is on.
pub fn spawn_dev_pill(
    commands: &mut Commands,
    parent: Entity,
    labels: &[&str],
    font: Handle<Font>,
) -> Vec<Entity> {
    let small = TextFont {
        font: font.into(),
        font_size: px(theme::font_s()).into(),
        ..default()
    };
    let pill = commands
        .spawn((
            DevPill,
            Name::new("Developer tools"),
            Node {
                position_type: PositionType::Absolute,
                left: px(CORNER),
                top: px(CORNER),
                column_gap: px(theme::space_s()),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    commands.spawn((
        Node {
            height: px(PILL_HEIGHT),
            padding: UiRect::axes(px(theme::space_m()), px(0)),
            align_items: AlignItems::Center,
            ..default()
        },
        stripes(),
        ChildOf(pill),
        children![(
            Text::new(tr(DEV_TAG)),
            small.clone(),
            TextColor(theme::panel()),
        )],
    ));
    labels
        .iter()
        .map(|label| {
            commands
                .spawn((
                    // the widget before the label, as in `button`
                    UiButton,
                    AccessibleLabel::new(*label),
                    TabIndex(0),
                    Hovered::default(),
                    FocusRing,
                    ThemedButton(ButtonVariant::Default),
                    Node {
                        height: px(PILL_HEIGHT),
                        border: UiRect::all(px(theme::bevel_width())),
                        padding: UiRect::axes(px(theme::space_m()), px(0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    raised_bevel(),
                    BackgroundColor(theme::raise()),
                    ChildOf(pill),
                    children![(Text::new(*label), small.clone(), TextColor(theme::text()))],
                ))
                .id()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn a_pill_has_a_button_per_label_and_goes_with_the_developer_mode() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(InterfaceSettings {
                developer_mode: true,
                ..default()
            });
        plugin(&mut app);
        let parent = app.world_mut().spawn_empty().id();
        let labels = ["Bench", "Save report"];
        let buttons = app
            .world_mut()
            .run_system_once(move |mut commands: Commands| {
                spawn_dev_pill(&mut commands, parent, &labels, Handle::default())
            })
            .unwrap();
        app.update();
        assert_eq!(buttons.len(), labels.len());
        for (button, label) in buttons.iter().zip(labels) {
            let node = app
                .world()
                .get::<bevy::a11y::AccessibilityNode>(*button)
                .unwrap();
            assert_eq!(node.label(), Some(label));
        }

        app.world_mut()
            .resource_mut::<InterfaceSettings>()
            .developer_mode = false;
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&DevPill>().iter(world).count(), 0);
        assert!(buttons.iter().all(|b| world.get_entity(*b).is_err()));
    }
}
