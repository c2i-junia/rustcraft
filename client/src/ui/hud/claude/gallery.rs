//! The pictures the threads looked at, in their transcripts: a thumbnail in place of the call of
//! `look`, filled once the game drew it (`super::picture::Gallery`), which a click shows large
//! over the game. A click or Escape closes it.

use bevy::{
    input::{keyboard::KeyboardInput, ButtonState},
    input_focus::{tab_navigation::TabIndex, FocusCause, FocusedInput, InputFocus},
    prelude::*,
};
use shared::claude::ThreadId;

use super::picture::Gallery;
use super::text;
use crate::i18n::tr;
use crate::state::GameState;
use crate::ui::theme;

/// The size of a thumbnail in a transcript.
const THUMB: Vec2 = Vec2::new(192.0, 120.0);
/// Over the drawer and its dialogs.
const VIEW_Z: i32 = 60;

/// The thumbnail of the `number`th picture `thread` asked for.
#[derive(Component)]
pub struct LookThumb {
    pub thread: ThreadId,
    pub number: usize,
    /// Whether it shows what the gallery has of it.
    filled: bool,
}

/// A picture shown large; it gives the focus back to `then` as it closes.
#[derive(Component)]
pub struct PictureView {
    then: Option<Entity>,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        fill_thumbs
            .run_if(any_with_component::<LookThumb>)
            .run_if(in_state(GameState::Game)),
    );
}

/// Spawns the thumbnail of the `number`th picture of `thread` in `parent`, empty until it is
/// drawn.
pub fn spawn_thumb(
    commands: &mut Commands,
    parent: Entity,
    thread: ThreadId,
    number: usize,
) -> Entity {
    commands
        .spawn((
            LookThumb {
                thread,
                number,
                filled: false,
            },
            Node {
                width: px(THUMB.x),
                height: px(THUMB.y),
                flex_shrink: 0.0,
                border: UiRect::all(px(1.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::slot()),
            BorderColor::all(theme::bevel_hi()),
            ChildOf(parent),
        ))
        .observe(enlarge)
        .id()
}

/// Shows in each thumbnail its picture once the game drew it, or that it could not.
fn fill_thumbs(
    gallery: Res<Gallery>,
    mut thumbs: Query<(Entity, &mut LookThumb)>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    for (entity, mut thumb) in &mut thumbs {
        if thumb.filled {
            continue;
        }
        let image = match gallery.get(thumb.thread, thumb.number) {
            Some(shot) => shot.image.clone(),
            // not drawn yet
            None if gallery.asked(thumb.thread) <= thumb.number => continue,
            // let go for newer ones
            None => None,
        };
        thumb.filled = true;
        match image {
            Some(image) => {
                commands.entity(entity).insert(ImageNode::new(image));
            }
            None => {
                let font = assets.load(crate::ui::assets::FONT_PATH);
                let words = tr("claude.picture.none");
                commands.spawn((
                    Pickable::IGNORE,
                    text(words, font, theme::font_s() * 0.85, theme::muted()),
                    ChildOf(entity),
                ));
            }
        }
    }
}

/// A click on a thumbnail shows its picture large.
fn enlarge(
    mut click: On<Pointer<Click>>,
    thumbs: Query<&ImageNode, With<LookThumb>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    // a call it is in does not fold under it
    click.propagate(false);
    let Ok(image) = thumbs.get(click.entity) else {
        return;
    };
    let view = commands
        .spawn((
            PictureView { then: focus.get() },
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::BLACK.with_alpha(0.75)),
            GlobalZIndex(VIEW_Z),
            TabIndex(0),
            DespawnOnExit(GameState::Game),
            children![(
                Pickable::IGNORE,
                ImageNode::new(image.image.clone()),
                Node {
                    width: percent(80),
                    max_height: percent(85),
                    aspect_ratio: Some(THUMB.x / THUMB.y),
                    border: UiRect::all(px(theme::bevel_width())),
                    ..default()
                },
                BorderColor::all(theme::bevel_hi()),
            )],
        ))
        .observe(|click: On<Pointer<Click>>, mut closing: Closing| {
            closing.close(click.entity);
        })
        .observe(
            |mut event: On<FocusedInput<KeyboardInput>>, mut closing: Closing| {
                let input = &event.input;
                if input.state == ButtonState::Pressed && input.key_code == KeyCode::Escape {
                    event.propagate(false);
                    closing.close(event.focused_entity);
                }
            },
        )
        .id();
    // it takes Escape, away from the field of the drawer
    focus.set(view, FocusCause::Navigated);
}

/// What closing a picture shown large takes.
#[derive(bevy::ecs::system::SystemParam)]
struct Closing<'w, 's> {
    views: Query<'w, 's, &'static PictureView>,
    focus: ResMut<'w, InputFocus>,
    commands: Commands<'w, 's>,
}

impl Closing<'_, '_> {
    fn close(&mut self, view: Entity) {
        let Ok(shown) = self.views.get(view) else {
            return;
        };
        match shown.then {
            Some(then) => self.focus.set(then, FocusCause::Navigated),
            None => self.focus.clear(),
        }
        self.commands.entity(view).despawn();
    }
}
