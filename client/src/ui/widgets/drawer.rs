//! The drawer: a panel that slides in from the right edge of the window, over the menus as over
//! the game, the screen behind it still showing under a veil. The friends
//! (`ui::menus::friends`) and the threads of Claude (`ui::hud::claude`) show in one.
//!
//! It is modal: Tab stays in it, and the focus goes back where it was once it closes.
//! `CloseDrawer` closes it, as a click on the veil does; what shows in it handles its keys.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input_focus::{tab_navigation::TabGroup, FocusCause, InputFocus},
    prelude::*,
    ui::{UiTransform, Val2},
};

use super::hints::HINT_BAR_HEIGHT;
use crate::ui::theme;

/// How long the drawer takes to slide in or out, in seconds.
const SLIDE_SECS: f32 = 0.18;
/// How dark the veil over the screen behind the drawer gets.
const VEIL_ALPHA: f32 = 0.5;

/// The root of a drawer: the veil over the whole window, which holds the panel.
#[derive(Component)]
pub struct Drawer {
    /// Where the focus goes back once the drawer closes.
    restore_focus: Option<Entity>,
    panel: Entity,
    /// How far the panel is in: 0 out of the window, 1 in place.
    shown: f32,
    closing: bool,
}

impl Drawer {
    /// Whether the drawer was asked to close: it slides out.
    pub fn is_closing(&self) -> bool {
        self.closing
    }

    /// Whether the drawer is in place: slid in, and not asked to close. The tests wait for it.
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        !self.closing && self.shown >= 1.0
    }
}

/// Closes a drawer, the focus back where it was.
#[derive(EntityEvent)]
pub struct CloseDrawer {
    /// The root of the drawer.
    pub entity: Entity,
}

/// What `spawn_drawer` takes.
pub struct DrawerSettings<'a> {
    /// The accessible label of the drawer.
    pub label: &'a str,
    /// The width of the panel, less in a window that is narrower.
    pub width: f32,
    /// What gets the focus back once the drawer closes.
    pub restore_focus: Option<Entity>,
    /// Whether the drawer shows and goes at once, as a player who reduced the motion asked.
    pub still: bool,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, slide.run_if(any_with_component::<Drawer>))
        .add_systems(PostUpdate, drop_closed)
        .add_observer(close);
}

/// Where the panel is while `shown` of it is in: it eases out as it comes in place.
fn slide_offset(shown: f32) -> Val2 {
    let out = (1.0 - shown.clamp(0.0, 1.0)).powi(3);
    Val2::new(Val::Percent(100.0 * out), Val::ZERO)
}

/// The veil while `shown` of the panel is in.
fn veil(shown: f32) -> Color {
    theme::bevel_lo().with_alpha(VEIL_ALPHA * shown.clamp(0.0, 1.0))
}

/// Spawns a drawer, which slides in: its root, and its panel, a column over the room of a hint
/// bar, where the caller spawns what it holds.
pub fn spawn_drawer(commands: &mut Commands, settings: &DrawerSettings) -> (Entity, Entity) {
    let shown = if settings.still { 1.0 } else { 0.0 };
    let panel = commands.spawn_empty().id();
    let root = commands
        .spawn((
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(settings.label),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            BackgroundColor(veil(shown)),
            Visibility::Visible,
            // over the pause menu (5), as the settings
            GlobalZIndex(6),
            TabGroup::modal(),
            Drawer {
                restore_focus: settings.restore_focus,
                panel,
                shown,
                closing: false,
            },
        ))
        .observe(|click: On<Pointer<Click>>, mut commands: Commands| {
            // a click on the veil itself, not on the panel over it
            if click.original_event_target() == click.entity {
                commands.trigger(CloseDrawer {
                    entity: click.entity,
                });
            }
        })
        .id();
    commands.entity(panel).insert((
        Node {
            position_type: PositionType::Absolute,
            right: px(0),
            top: px(0),
            bottom: px(HINT_BAR_HEIGHT),
            width: px(settings.width),
            max_width: percent(100),
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_m()),
            padding: UiRect::all(px(theme::space_l())),
            border: UiRect::left(px(theme::bevel_width())),
            ..default()
        },
        BackgroundColor(theme::panel()),
        BorderColor::all(theme::bevel_hi()),
        UiTransform {
            translation: slide_offset(shown),
            ..UiTransform::IDENTITY
        },
        ChildOf(root),
    ));
    (root, panel)
}

/// Asks the drawer to close: it slides out, and the focus goes back where it was at once.
fn close(
    event: On<CloseDrawer>,
    mut drawers: Query<&mut Drawer>,
    exists: Query<()>,
    settings: Option<Res<crate::camera::ViewSettings>>,
    mut focus: ResMut<InputFocus>,
) {
    let Ok(mut drawer) = drawers.get_mut(event.entity) else {
        return;
    };
    if drawer.closing {
        return;
    }
    drawer.closing = true;
    if motion_reduced(settings.as_deref()) {
        drawer.shown = 0.0;
    }
    match drawer.restore_focus.filter(|&e| exists.contains(e)) {
        Some(opener) => focus.set(opener, FocusCause::Navigated),
        None => focus.clear(),
    }
}

/// Whether the player asked the screen effects to keep still: the drawer then shows and goes at
/// once.
pub fn motion_reduced(settings: Option<&crate::camera::ViewSettings>) -> bool {
    settings.is_some_and(|settings| settings.reduce_motion)
}

/// Slides the panel in, or out once asked to close, the veil with it. The clock is the real
/// one: the game's stands still while a solo world is paused.
fn slide(
    time: Res<Time<Real>>,
    mut drawers: Query<(&mut Drawer, &mut BackgroundColor)>,
    mut panels: Query<&mut UiTransform>,
) {
    for (mut drawer, mut scrim) in &mut drawers {
        let target = if drawer.closing { 0.0 } else { 1.0 };
        if drawer.shown == target {
            continue;
        }
        let step = time.delta_secs() / SLIDE_SECS;
        drawer.shown = if drawer.closing {
            (drawer.shown - step).max(0.0)
        } else {
            (drawer.shown + step).min(1.0)
        };
        scrim.0 = veil(drawer.shown);
        if let Ok(mut transform) = panels.get_mut(drawer.panel) {
            transform.translation = slide_offset(drawer.shown);
        }
    }
}

/// Removes the drawer that slid out. After the frame: the Escape that closed it must not reach
/// the screen behind, which looks for the drawer.
fn drop_closed(drawers: Query<(Entity, &Drawer)>, mut commands: Commands) {
    for (entity, drawer) in &drawers {
        if drawer.closing && drawer.shown <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drawer_slides_from_out_of_the_window_to_its_place() {
        assert_eq!(slide_offset(1.0), Val2::new(Val::Percent(0.0), Val::ZERO));
        assert_eq!(slide_offset(0.0), Val2::new(Val::Percent(100.0), Val::ZERO));
        let Val::Percent(half) = slide_offset(0.5).x else {
            panic!("a share of the width of the panel");
        };
        assert!(half > 0.0 && half < 100.0);
        assert_eq!(veil(0.0).alpha(), 0.0);
        assert!(veil(1.0).alpha() > veil(0.5).alpha());
    }
}
