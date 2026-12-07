//! The tab bar: a row of tabs on a `RadioGroup`, wired like the segmented control.
//!
//! The bar takes the focus and the arrow keys; callers observe `On<TabChange>` on it and show the
//! content of the chosen tab. A bar with `TabsOnArrows` also changes tab on Left and Right while
//! the focus is elsewhere in its screen (a card of a shop), unless the player is typing.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input_focus::{tab_navigation::TabIndex, InputFocus},
    picking::hover::Hovered,
    prelude::*,
    ui::Checked,
    ui_widgets::{RadioButton, RadioGroup, ValueChange},
};

use super::{
    focus::FocusRing,
    segmented::{check_chosen, style_options, ChoiceOption, OptionLook},
};
use crate::ui::hud::UIMode;
use crate::ui::theme;

/// What `spawn_tabs` builds.
pub struct Tabs<'a> {
    /// The accessible label of the bar.
    pub label: &'a str,
    pub tabs: &'a [&'a str],
    /// The index of the tab checked at first.
    pub selected: usize,
}

/// The tab `index` of a tab bar.
#[derive(Component)]
pub struct TabButton(pub usize);

/// A tab bar whose tabs Left and Right change wherever the focus is: that of a screen whose other
/// keys need no arrows (a shop, the Workshop).
#[derive(Component)]
pub struct TabsOnArrows;

/// Triggered on a tab bar when the player checks another tab.
#[derive(EntityEvent)]
pub struct TabChange {
    pub entity: Entity,
    pub index: usize,
}

/// Spawns a tab bar, without a parent, and returns it.
pub fn spawn_tabs(commands: &mut Commands, tabs: &Tabs, font: Handle<Font>) -> Entity {
    let bar = commands
        .spawn((
            RadioGroup,
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::TabList)),
            AccessibleLabel::new(tabs.label),
            TabIndex(0),
            FocusRing,
            Node {
                column_gap: px(theme::space_xs()),
                ..default()
            },
        ))
        .observe(choose_tab)
        .id();
    for (index, label) in tabs.tabs.iter().enumerate() {
        let checked = index == tabs.selected;
        let look = TabButton::look(checked, false);
        let mut tab = commands.spawn((
            RadioButton,
            AccessibilityNode(accesskit::Node::new(Role::Tab)),
            AccessibleLabel::new(*label),
            TabButton(index),
            Hovered::default(),
            Node {
                border: UiRect::all(px(theme::bevel_width())),
                padding: UiRect::axes(px(theme::space_l()), px(theme::space_s())),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(look.background),
            look.border,
            ChildOf(bar),
            children![(
                Text::new(*label),
                TextFont {
                    font: font.clone().into(),
                    font_size: px(theme::font_m()).into(),
                    ..default()
                },
                TextColor(look.text),
            )],
        ));
        if checked {
            tab.insert(Checked);
        }
    }
    bar
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (style_options::<TabButton>, step_tabs_on_arrows));
}

/// Left and Right check the tab before or after the one checked, round the bar, on the bars with
/// `TabsOnArrows` that have not the focus (theirs take the arrows themselves), unless the player
/// is typing.
fn step_tabs_on_arrows(
    keys: Res<ButtonInput<KeyCode>>,
    ui_mode: Option<Res<UIMode>>,
    focus: Option<Res<InputFocus>>,
    bars: Query<(Entity, &Children), With<TabsOnArrows>>,
    tabs: Query<Has<Checked>, With<TabButton>>,
    mut commands: Commands,
) {
    if ui_mode.is_some_and(|mode| *mode == UIMode::Typing) {
        return;
    }
    let step = if keys.just_pressed(KeyCode::ArrowLeft) {
        -1
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        1
    } else {
        return;
    };
    for (bar, children) in &bars {
        if focus.as_ref().is_some_and(|focus| focus.get() == Some(bar)) {
            continue;
        }
        let row: Vec<(Entity, bool)> = children
            .iter()
            .filter_map(|tab| Some((tab, tabs.get(tab).ok()?)))
            .collect();
        if row.len() < 2 {
            continue;
        }
        let current = row.iter().position(|(_, checked)| *checked).unwrap_or(0);
        let next = (current as isize + step).rem_euclid(row.len() as isize) as usize;
        commands.trigger(ValueChange::<Entity> {
            source: bar,
            value: row[next].0,
            is_final: true,
        });
    }
}

/// Checks the chosen tab and tells the callers.
fn choose_tab(
    change: On<ValueChange<Entity>>,
    children: Query<&Children>,
    tabs: Query<&TabButton>,
    mut commands: Commands,
) {
    if let Some(index) = check_chosen(&change, &children, &tabs, &mut commands) {
        commands.trigger(TabChange {
            entity: change.source,
            index,
        });
    }
}

impl ChoiceOption for TabButton {
    fn index(&self) -> usize {
        self.0
    }

    fn look(checked: bool, hovered: bool) -> OptionLook {
        let raised = BorderColor {
            top: theme::bevel_hi(),
            left: theme::bevel_hi(),
            bottom: theme::bevel_lo(),
            right: theme::bevel_lo(),
        };
        if checked {
            // the checked tab opens onto the panel under it, underlined in the accent
            OptionLook {
                background: theme::panel(),
                border: BorderColor {
                    bottom: theme::accent(),
                    ..raised
                },
                text: theme::text(),
            }
        } else {
            OptionLook {
                background: if hovered {
                    theme::raise_hover()
                } else {
                    theme::raise()
                },
                border: raised,
                text: theme::muted(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use accesskit::Role;
    use bevy::a11y::AccessibilityNode;

    use super::*;

    #[test]
    fn the_tab_list_and_its_tabs_have_their_roles() {
        let mut world = World::new();
        let tabs = Tabs {
            label: "Settings",
            tabs: &["Controls", "Audio"],
            selected: 1,
        };
        let list = spawn_tabs(&mut world.commands(), &tabs, Handle::default());
        world.flush();
        let node = world.get::<AccessibilityNode>(list).unwrap();
        assert_eq!(node.role(), Role::TabList);
        assert_eq!(node.label(), Some("Settings"));
        let children = world.get::<Children>(list).unwrap().to_vec();
        let tabs: Vec<_> = children
            .iter()
            .map(|tab| {
                let node = world.get::<AccessibilityNode>(*tab).unwrap();
                (node.role(), node.label().map(str::to_string))
            })
            .collect();
        assert_eq!(
            tabs,
            [
                (Role::Tab, Some("Controls".to_string())),
                (Role::Tab, Some("Audio".to_string()))
            ]
        );
        assert!(world.get::<Checked>(children[1]).is_some());
        assert!(world.get::<Checked>(children[0]).is_none());
    }

    #[derive(Resource, Default)]
    struct Chosen(Vec<usize>);

    #[test]
    fn the_arrows_change_the_tab_of_a_bar_on_arrows_round_it_unless_typing() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Chosen>()
            .insert_resource(UIMode::Opened)
            .add_systems(Update, step_tabs_on_arrows);
        let tabs = Tabs {
            label: "Shop",
            tabs: &["Blocks", "Weapons", "Tools"],
            selected: 0,
        };
        let bar = spawn_tabs(&mut app.world_mut().commands(), &tabs, Handle::default());
        app.world_mut().flush();
        app.world_mut()
            .entity_mut(bar)
            .insert(TabsOnArrows)
            .observe(|change: On<TabChange>, mut chosen: ResMut<Chosen>| {
                chosen.0.push(change.index);
            });
        let press = |app: &mut App, key: KeyCode| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(key);
            keys.clear();
            keys.press(key);
            app.update();
        };
        press(&mut app, KeyCode::ArrowRight);
        press(&mut app, KeyCode::ArrowRight);
        press(&mut app, KeyCode::ArrowRight);
        press(&mut app, KeyCode::ArrowLeft);
        assert_eq!(app.world().resource::<Chosen>().0, [1, 2, 0, 2]);
        app.insert_resource(UIMode::Typing);
        press(&mut app, KeyCode::ArrowLeft);
        assert_eq!(app.world().resource::<Chosen>().0.len(), 4);
    }
}
