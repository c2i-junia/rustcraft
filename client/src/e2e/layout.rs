//! A check of the structure of a screen, without pixels: what a player reads or clicks is in the
//! window, two controls do not cover each other, and a text fits its box. It holds however the
//! fonts, the textures or the content change, unlike a golden.

use accesskit::Role;
use bevy::a11y::AccessibilityNode;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::ui::{CalculatedClip, UiGlobalTransform};
use bevy::window::PrimaryWindow;

use super::harness::Harness;
use super::locator::is_shown;

/// How far, in physical pixels, an element may go past the window or into another one: the
/// rounding of the layout.
const SLACK: f32 = 1.0;

/// The roles of the widgets a player acts on.
const INTERACTIVE_ROLES: [Role; 12] = [
    Role::Button,
    Role::CheckBox,
    Role::RadioButton,
    Role::Slider,
    Role::SpinButton,
    Role::Switch,
    Role::Tab,
    Role::TextInput,
    Role::ComboBox,
    Role::Link,
    Role::MenuItem,
    Role::ListBoxOption,
];

/// An element of the screen the checks look at.
struct Element {
    entity: Entity,
    /// Its rectangle in physical pixels, cut by what clips it.
    rect: Rect,
    /// Its rectangle before the cut.
    whole: Rect,
    /// The topmost ancestor of its UI tree: an overlay (a dialog, the pause menu) is a tree of
    /// its own, drawn over another.
    root: Entity,
}

/// The rectangle of `entity` in physical pixels, if it is a laid out node: the box that holds it
/// as it is drawn, turned or scaled by its `UiTransform`.
fn rect_of(world: &World, entity: Entity) -> Option<Rect> {
    let transform = world.get::<UiGlobalTransform>(entity)?;
    let half = world.get::<ComputedNode>(entity)?.size() / 2.0;
    let m = transform.matrix2;
    let extent = Vec2::new(
        m.x_axis.x.abs() * half.x + m.y_axis.x.abs() * half.y,
        m.x_axis.y.abs() * half.x + m.y_axis.y.abs() * half.y,
    );
    Some(Rect::from_center_half_size(transform.translation, extent))
}

/// Whether `entity` is turned: its width is then not along the width of the screen.
fn is_turned(world: &World, entity: Entity) -> bool {
    world
        .get::<UiGlobalTransform>(entity)
        .is_some_and(|transform| transform.matrix2.x_axis.y.abs() > 1e-3)
}

/// The element `entity` is, once clipped, or `None` when nothing of it shows.
fn element(world: &World, entity: Entity) -> Option<Element> {
    if !is_shown(world, entity) {
        return None;
    }
    let whole = rect_of(world, entity)?;
    let rect = match world.get::<CalculatedClip>(entity) {
        Some(clip) => whole.intersect(clip.clip),
        None => whole,
    };
    if rect.width() <= SLACK || rect.height() <= SLACK {
        return None;
    }
    let mut root = entity;
    while let Some(parent) = world.get::<ChildOf>(root) {
        root = parent.parent();
    }
    Some(Element {
        entity,
        rect,
        whole,
        root,
    })
}

/// Whether a player acts on `entity`: Tab reaches it, or it carries the role of a widget.
fn is_interactive(world: &World, entity: Entity) -> bool {
    world
        .get::<TabIndex>(entity)
        .is_some_and(|index| index.0 >= 0)
        || world
            .get::<AccessibilityNode>(entity)
            .is_some_and(|node| INTERACTIVE_ROLES.contains(&node.role()))
}

/// The text `entity` shows, its spans included.
fn text_of(world: &World, entity: Entity) -> Option<String> {
    let mut content = world.get::<Text>(entity)?.0.clone();
    if let Some(children) = world.get::<Children>(entity) {
        for child in children.iter() {
            if let Some(span) = world.get::<TextSpan>(child) {
                content.push_str(&span.0);
            }
        }
    }
    Some(content)
}

/// What names `entity` in a message: its `Name`, its role and label, and its text.
fn describe(world: &World, entity: Entity) -> String {
    let mut parts = vec![format!("{entity}")];
    if let Some(name) = world.get::<Name>(entity) {
        parts.push(format!("Name {:?}", name.as_str()));
    }
    if let Some(node) = world.get::<AccessibilityNode>(entity) {
        parts.push(format!(
            "{:?} {:?}",
            node.role(),
            node.label().unwrap_or_default()
        ));
    }
    if let Some(text) = text_of(world, entity) {
        parts.push(format!("text {text:?}"));
    }
    parts.join(", ")
}

fn show(rect: Rect) -> String {
    format!(
        "({:.0}, {:.0})..({:.0}, {:.0})",
        rect.min.x, rect.min.y, rect.max.x, rect.max.y
    )
}

/// Whether `ancestor` holds `entity`, or is it.
fn is_within(world: &World, entity: Entity, ancestor: Entity) -> bool {
    let mut current = entity;
    loop {
        if current == ancestor {
            return true;
        }
        match world.get::<ChildOf>(current) {
            Some(parent) => current = parent.parent(),
            None => return false,
        }
    }
}

/// What is wrong with the layout of the screen of `world`, one line each.
fn layout_defects(world: &mut World) -> Vec<String> {
    let Ok(window) = world
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(world)
    else {
        return Vec::new();
    };
    let screen = Rect::new(
        0.0,
        0.0,
        window.resolution.physical_width() as f32,
        window.resolution.physical_height() as f32,
    );
    let nodes: Vec<Entity> = world
        .query_filtered::<Entity, With<ComputedNode>>()
        .iter(world)
        .collect();
    let world: &World = world;
    let texts: Vec<Element> = nodes
        .iter()
        // an empty text shows nothing, wherever it is
        .filter(|&&entity| text_of(world, entity).is_some_and(|text| !text.trim().is_empty()))
        .filter_map(|&entity| element(world, entity))
        .collect();
    let controls: Vec<Element> = nodes
        .iter()
        .filter(|&&entity| is_interactive(world, entity))
        .filter_map(|&entity| element(world, entity))
        .collect();
    let mut defects = Vec::new();

    // (a) What a player reads or clicks is in the window
    for item in texts.iter().chain(&controls) {
        let inside = item.rect.min.x >= screen.min.x - SLACK
            && item.rect.min.y >= screen.min.y - SLACK
            && item.rect.max.x <= screen.max.x + SLACK
            && item.rect.max.y <= screen.max.y + SLACK;
        if !inside {
            defects.push(format!(
                "out of the window {}: {} at {}",
                show(screen),
                describe(world, item.entity),
                show(item.rect)
            ));
        }
    }

    // (b) Two controls of the same layer do not cover each other
    for (i, a) in controls.iter().enumerate() {
        for b in &controls[i + 1..] {
            if a.root != b.root
                || is_within(world, a.entity, b.entity)
                || is_within(world, b.entity, a.entity)
            {
                continue;
            }
            let common = a.rect.intersect(b.rect);
            if common.width() > SLACK && common.height() > SLACK {
                defects.push(format!(
                    "overlapping controls: {} at {} and {} at {}",
                    describe(world, a.entity),
                    show(a.rect),
                    describe(world, b.entity),
                    show(b.rect)
                ));
            }
        }
    }

    // (c) A text is no wider than the box that holds it: wider, it is cut
    for text in &texts {
        let Some(parent) = world.get::<ChildOf>(text.entity).map(ChildOf::parent) else {
            continue;
        };
        let (Some(holder), Some(node)) =
            (rect_of(world, parent), world.get::<ComputedNode>(parent))
        else {
            continue;
        };
        if !is_shown(world, parent) || is_turned(world, text.entity) || is_turned(world, parent) {
            continue;
        }
        // a text placed out of the flow, as a name beside its mark, is not held by its parent
        if world
            .get::<Node>(text.entity)
            .is_some_and(|node| node.position_type == PositionType::Absolute)
        {
            continue;
        }
        let room = node.content_box().width().min(holder.width());
        if text.whole.width() > room + SLACK {
            defects.push(format!(
                "text wider than its box: {} is {:.0} px wide in {} of {:.0} px",
                describe(world, text.entity),
                text.whole.width(),
                describe(world, parent),
                room
            ));
        }
    }
    defects
}

impl Harness {
    /// Checks the structure of the screen, without pixels: every visible text and control is
    /// within the window, two visible controls of the same UI tree do not overlap by more than a
    /// pixel unless one holds the other, and no text is wider than the box that holds it (a
    /// turned text is not checked for its width). Elements clipped away by a scroll area, and
    /// empty texts, are left out. Fails naming each element (`Name`,
    /// role and label, text) and its rectangle in physical pixels.
    #[track_caller]
    pub fn assert_layout_sane(&mut self) {
        let defects = layout_defects(self.world_mut());
        assert!(
            defects.is_empty(),
            "the layout of the screen is broken:\n  {}",
            defects.join("\n  ")
        );
    }
}

#[cfg(test)]
mod tests {
    use accesskit::Role;
    use bevy::input::keyboard::KeyCode;

    use crate::e2e::game::enter_world;
    use crate::e2e::harness::{Harness, Options, SCREEN, STARTUP};
    use crate::e2e::locator::Locator as L;
    use crate::e2e::seed::GameFolder;
    use crate::i18n::tr;
    use crate::state::GameState;
    use crate::ui::hud::hotbar::Hotbar;
    use crate::ui::hud::InventoryRoot;
    use crate::ui::menus::pause::PAUSE_TITLE;
    use crate::ui::menus::settings::{SettingsRoot, SettingsTab};
    use crate::ui::menus::MenuState;
    use bevy::input_focus::tab_navigation::TabIndex;
    use bevy::prelude::*;

    use super::layout_defects;

    /// The smallest resolution, the design height, and `UiScale` 1.5.
    const RESOLUTIONS: [(u32, u32); 3] = [(800, 600), (1280, 720), (1920, 1080)];

    impl Harness {
        /// Opens the menu screen `state`, waits for it to be laid out with its images, and checks
        /// its layout.
        #[track_caller]
        fn check_menu(&mut self, state: MenuState) {
            self.world_mut()
                .resource_mut::<NextState<MenuState>>()
                .set(state);
            self.wait_until("the menu screen", SCREEN, |w| {
                *w.resource::<State<MenuState>>().get() == state
            });
            self.frames(3);
            self.wait_for_ui_images();
            self.frames(1);
            self.assert_layout_sane();
        }

        /// Checks each tab of the settings, open on the screen.
        #[track_caller]
        fn check_settings_tabs(&mut self) {
            self.wait_for(&L::marker::<SettingsRoot>(), SCREEN);
            for tab in SettingsTab::ALL {
                self.click(&L::role(Role::Tab, tab.label()));
                // the panel of the tab is spawned again, then laid out
                self.frames(3);
                self.assert_layout_sane();
            }
        }
    }

    /// The checks find a control out of the window, two controls over each other, and a text
    /// wider than its box; then the main screens of the menus, at three resolutions, pass
    /// `assert_layout_sane`. One client for both.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_menus_are_laid_out_sanely_at_three_resolutions() {
        let mut h = Harness::start(GameFolder::new().with_world("Layout"), Options::default());
        h.wait_until("the main menu", STARTUP, |w| {
            *w.resource::<State<MenuState>>().get() == MenuState::Main
        });

        // A broken layout is found
        h.frames(2);
        assert_eq!(layout_defects(h.world_mut()), Vec::<String>::new());
        let at = |left: f32, top: f32| Node {
            position_type: PositionType::Absolute,
            left: px(left),
            top: px(top),
            width: px(60),
            height: px(30),
            ..default()
        };
        let world = h.world_mut();
        let beyond = world
            .spawn((Name::new("Beyond"), Button, TabIndex(0), at(-100.0, 10.0)))
            .id();
        // two controls of the same tree; those of two trees are an overlay over a screen
        let overlapping = world
            .spawn((
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                children![
                    (Name::new("Under"), Button, TabIndex(0), at(10.0, 100.0)),
                    (Name::new("Over"), Button, TabIndex(0), at(30.0, 110.0)),
                ],
            ))
            .id();
        let too_long = world
            .spawn((
                Node {
                    width: px(20),
                    ..at(10.0, 200.0)
                },
                children![(
                    Text::new("A text far too long for its box"),
                    Node {
                        flex_shrink: 0.0,
                        ..default()
                    },
                    TextLayout::no_wrap(),
                )],
            ))
            .id();
        h.frames(3);
        let defects = layout_defects(h.world_mut()).join("\n");
        assert!(
            defects.contains("out of the window") && defects.contains("Beyond"),
            "{defects}"
        );
        assert!(
            defects.contains("overlapping controls")
                && defects.contains("Under")
                && defects.contains("Over"),
            "{defects}"
        );
        assert!(defects.contains("text wider than its box"), "{defects}");
        for broken in [beyond, overlapping, too_long] {
            h.world_mut().entity_mut(broken).despawn();
        }
        h.frames(2);

        for (width, height) in RESOLUTIONS {
            h.resize(width, height);
            h.check_menu(MenuState::Main);
            h.check_menu(MenuState::Solo);
            h.check_menu(MenuState::Multi);
            h.check_menu(MenuState::Settings);
            h.check_settings_tabs();
            h.check_menu(MenuState::Main);
        }
    }

    /// In a world, the HUD, the pause menu, the settings over it and the inventory, at three
    /// resolutions, pass `assert_layout_sane`.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_screens_of_a_world_are_laid_out_sanely_at_three_resolutions() {
        let mut h = enter_world(GameFolder::new().with_world("Layout"), "Layout");
        let pause = || L::role(Role::Dialog, tr(PAUSE_TITLE));
        for (width, height) in RESOLUTIONS {
            h.resize(width, height);
            h.frames(3);
            h.wait_for(&L::marker::<Hotbar>(), SCREEN);
            h.assert_layout_sane();

            h.press(KeyCode::Escape);
            h.wait_for(&pause(), SCREEN);
            h.frames(3);
            h.assert_layout_sane();
            h.click(&L::role(Role::Button, tr("settings.title")).within(pause()));
            h.check_settings_tabs();
            h.press(KeyCode::Escape);
            h.wait_for(&pause(), SCREEN);
            h.press(KeyCode::Escape);
            h.frames(2);
            assert_eq!(h.game_state(), GameState::Game);

            h.press(KeyCode::KeyE);
            h.wait_for(&L::marker::<InventoryRoot>(), SCREEN);
            h.frames(3);
            h.assert_layout_sane();
            h.press(KeyCode::KeyE);
            h.frames(2);
        }
    }
}
