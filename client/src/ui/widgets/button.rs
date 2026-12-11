//! The themed button: a `ui_widgets` button with the bevelled, raised look of the UI.
//!
//! Callers observe `On<Activate>` on the entity; disabling it is inserting `InteractionDisabled`.

use bevy::{
    ecs::entity::EntityHashSet,
    input::{keyboard::KeyboardInput, ButtonState},
    input_focus::{tab_navigation::TabIndex, FocusedInput},
    picking::hover::Hovered,
    prelude::*,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::Button as UiButton,
};

use super::focus::FocusRing;
use crate::ui::theme;

/// The look of a button.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum ButtonVariant {
    #[default]
    Default,
    /// A green call to action.
    Primary,
    /// A red, destructive action.
    Danger,
    /// No surface until the cursor is over it.
    Ghost,
}

/// Marks a button built by `button`, and keeps its look in step with its state.
#[derive(Component)]
pub struct ThemedButton(pub ButtonVariant);

/// A themed button showing `label`. Observe `On<Activate>` on it.
pub fn button(label: &str, variant: ButtonVariant, font: Handle<Font>) -> impl Bundle {
    let colors = button_colors(variant, false, false, false);
    (
        // the widget before the label: its `Role::Button` must win over the label's default node
        UiButton,
        AccessibleLabel::new(label),
        TabIndex(0),
        Hovered::default(),
        FocusRing,
        ThemedButton(variant),
        Node {
            border: UiRect::all(px(theme::bevel_width())),
            padding: UiRect::axes(px(theme::space_l()), px(theme::space_s())),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        colors.border,
        BackgroundColor(colors.background),
        children![(
            Text::new(label),
            TextFont {
                font: font.into(),
                font_size: px(theme::font_m()).into(),
                ..default()
            },
            TextColor(colors.text),
        )],
    )
}

/// A themed button for a narrow panel: less room around a smaller label.
pub fn small_button(
    commands: &mut Commands,
    label: &str,
    variant: ButtonVariant,
    font: &Handle<Font>,
) -> Entity {
    let entity = commands.spawn(button(label, variant, font.clone())).id();
    commands.queue(move |world: &mut World| {
        let padding = UiRect::axes(px(theme::space_s()), px(theme::space_xs()));
        shrink(world, entity, padding);
    });
    entity
}

/// Makes `control`, a button or a tab, as small as a narrow panel needs: `padding` around a
/// smaller label.
pub fn shrink(world: &mut World, control: Entity, padding: UiRect) {
    let Ok(mut entity) = world.get_entity_mut(control) else {
        return;
    };
    if let Some(mut node) = entity.get_mut::<Node>() {
        node.padding = padding;
    }
    let children: Vec<Entity> = entity
        .get::<Children>()
        .map(|children| children.to_vec())
        .unwrap_or_default();
    for child in children {
        if let Some(mut font) = world.get_mut::<TextFont>(child) {
            font.font_size = px(theme::font_s()).into();
        }
    }
}

/// Shows `label` on a button built by `button`: its text and its accessible label.
pub fn set_label(label: &str) -> impl EntityCommand {
    let label = label.to_string();
    move |mut button: EntityWorldMut| {
        button.insert(AccessibleLabel::new(label.clone()));
        let children: Vec<Entity> = button
            .get::<Children>()
            .map(|children| children.to_vec())
            .unwrap_or_default();
        button.world_scope(|world| {
            for child in children {
                if let Some(mut text) = world.get_mut::<Text>(child) {
                    text.0.clone_from(&label);
                }
            }
        });
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (style_buttons, style_released_buttons))
        .add_observer(forward_keypad_enter);
}

/// Bevy's button matches the physical Enter key. Forward keypad Enter through its
/// activation path while preserving the original key in the input state.
fn forward_keypad_enter(
    mut event: On<FocusedInput<KeyboardInput>>,
    buttons: Query<(), With<UiButton>>,
    mut commands: Commands,
) {
    let input = &event.input;
    if input.key_code == KeyCode::NumpadEnter
        && input.state == ButtonState::Pressed
        && !input.repeat
        && buttons.contains(event.focused_entity)
    {
        event.propagate(false);
        let mut enter = event.event().clone();
        enter.input.key_code = KeyCode::Enter;
        commands.trigger(enter);
    }
}

/// The colours of a button in a given state.
struct ButtonColors {
    background: Color,
    border: BorderColor,
    text: Color,
}

fn button_colors(
    variant: ButtonVariant,
    hovered: bool,
    pressed: bool,
    disabled: bool,
) -> ButtonColors {
    // a disabled button ignores the cursor
    let (hovered, pressed) = (hovered && !disabled, pressed && !disabled);
    let surface = if hovered {
        theme::raise_hover()
    } else {
        theme::raise()
    };
    let (background, text) = match variant {
        ButtonVariant::Default => (surface, theme::text()),
        ButtonVariant::Primary => (
            if hovered {
                theme::ok_hover()
            } else {
                theme::ok()
            },
            theme::panel(),
        ),
        ButtonVariant::Danger => (
            if hovered {
                theme::danger_hover()
            } else {
                theme::danger()
            },
            theme::panel(),
        ),
        ButtonVariant::Ghost if hovered || pressed => (theme::raise_hover(), theme::text()),
        ButtonVariant::Ghost => (Color::NONE, theme::text()),
    };
    let (light, dark) = if pressed {
        (theme::bevel_lo(), theme::bevel_hi())
    } else {
        (theme::bevel_hi(), theme::bevel_lo())
    };
    let border = if variant == ButtonVariant::Ghost && !hovered && !pressed {
        BorderColor::all(Color::NONE)
    } else {
        BorderColor {
            top: light,
            left: light,
            bottom: dark,
            right: dark,
        }
    };
    let fade = |color: Color| {
        if disabled {
            color.with_alpha(color.alpha() * theme::disabled_alpha())
        } else {
            color
        }
    };
    ButtonColors {
        background: fade(background),
        border: BorderColor {
            top: fade(border.top),
            right: fade(border.right),
            bottom: fade(border.bottom),
            left: fade(border.left),
        },
        text: fade(text),
    }
}

type StateChanged = Or<(
    Changed<Hovered>,
    Added<Pressed>,
    Added<InteractionDisabled>,
    Added<ThemedButton>,
)>;

type Buttons<'w, 's> = Query<
    'w,
    's,
    (
        &'static ThemedButton,
        &'static Hovered,
        Has<Pressed>,
        Has<InteractionDisabled>,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
        &'static Children,
    ),
>;

/// Applies the look of a button to itself and to its label.
fn apply_style(button: Entity, buttons: &mut Buttons, texts: &mut Query<&mut TextColor>) {
    let Ok((variant, hovered, pressed, disabled, mut background, mut border, children)) =
        buttons.get_mut(button)
    else {
        return;
    };
    let colors = button_colors(variant.0, hovered.0, pressed, disabled);
    background.0 = colors.background;
    *border = colors.border;
    for child in children {
        if let Ok(mut text) = texts.get_mut(*child) {
            text.0 = colors.text;
        }
    }
}

pub(crate) fn style_buttons(
    changed: Query<Entity, (With<ThemedButton>, StateChanged)>,
    mut buttons: Buttons,
    mut texts: Query<&mut TextColor>,
) {
    for button in &changed {
        apply_style(button, &mut buttons, &mut texts);
    }
}

/// Restyles the buttons that stopped being pressed or disabled.
fn style_released_buttons(
    mut released: RemovedComponents<Pressed>,
    mut enabled: RemovedComponents<InteractionDisabled>,
    mut buttons: Buttons,
    mut texts: Query<&mut TextColor>,
) {
    let entities: EntityHashSet = released.read().chain(enabled.read()).collect();
    for button in entities {
        apply_style(button, &mut buttons, &mut texts);
    }
}

#[cfg(test)]
mod tests {
    use accesskit::Role;
    use bevy::a11y::AccessibilityNode;

    use super::*;

    fn edges(border: &BorderColor) -> [Color; 4] {
        [border.top, border.left, border.bottom, border.right]
    }

    #[test]
    fn a_default_button_is_raised_and_lightens_on_hover() {
        let rest = button_colors(ButtonVariant::Default, false, false, false);
        assert_eq!(rest.background, theme::raise());
        assert_eq!(
            edges(&rest.border),
            [
                theme::bevel_hi(),
                theme::bevel_hi(),
                theme::bevel_lo(),
                theme::bevel_lo()
            ]
        );
        assert_eq!(rest.text, theme::text());
        let hover = button_colors(ButtonVariant::Default, true, false, false);
        assert_eq!(hover.background, theme::raise_hover());
    }

    const VARIANTS: [ButtonVariant; 4] = [
        ButtonVariant::Default,
        ButtonVariant::Primary,
        ButtonVariant::Danger,
        ButtonVariant::Ghost,
    ];

    #[test]
    fn pressing_inverts_the_bevel() {
        for variant in VARIANTS {
            let pressed = button_colors(variant, true, true, false);
            assert_eq!(
                edges(&pressed.border),
                [
                    theme::bevel_lo(),
                    theme::bevel_lo(),
                    theme::bevel_hi(),
                    theme::bevel_hi()
                ],
                "{variant:?}"
            );
        }
    }

    #[test]
    fn every_variant_changes_on_hover() {
        for variant in VARIANTS {
            let rest = button_colors(variant, false, false, false);
            let hover = button_colors(variant, true, false, false);
            assert_ne!(rest.background, hover.background, "{variant:?}");
        }
    }

    #[test]
    fn a_disabled_button_is_at_40_percent() {
        for variant in [
            ButtonVariant::Default,
            ButtonVariant::Primary,
            ButtonVariant::Danger,
            ButtonVariant::Ghost,
        ] {
            let normal = button_colors(variant, false, false, false);
            let disabled = button_colors(variant, false, false, true);
            let fades = |normal: Color, faded: Color| {
                assert_eq!(faded.alpha(), normal.alpha() * theme::disabled_alpha());
            };
            fades(normal.background, disabled.background);
            fades(normal.text, disabled.text);
            for (n, d) in edges(&normal.border)
                .into_iter()
                .zip(edges(&disabled.border))
            {
                fades(n, d);
            }
            // the cursor changes nothing
            let touched = button_colors(variant, true, true, true);
            assert_eq!(touched.background, disabled.background);
            assert_eq!(edges(&touched.border), edges(&disabled.border));
            assert_eq!(touched.text, disabled.text);
        }
    }

    #[test]
    fn the_variants_have_their_colours() {
        let primary = button_colors(ButtonVariant::Primary, false, false, false);
        assert_eq!(
            (primary.background, primary.text),
            (theme::ok(), theme::panel())
        );
        let danger = button_colors(ButtonVariant::Danger, false, false, false);
        assert_eq!(
            (danger.background, danger.text),
            (theme::danger(), theme::panel())
        );
        let ghost = button_colors(ButtonVariant::Ghost, false, false, false);
        assert_eq!(ghost.background, Color::NONE);
        assert_eq!(edges(&ghost.border), [Color::NONE; 4]);
        assert_eq!(ghost.text, theme::text());
        let hover = button_colors(ButtonVariant::Ghost, true, false, false);
        assert_eq!(hover.background, theme::raise_hover());
    }

    #[test]
    fn a_button_has_the_button_role_and_its_label() {
        let mut world = World::new();
        let id = world
            .spawn(button("Play", ButtonVariant::Default, Handle::default()))
            .id();
        let node = world.get::<AccessibilityNode>(id).unwrap();
        assert_eq!(node.role(), Role::Button);
        assert_eq!(node.label(), Some("Play"));
    }
}
