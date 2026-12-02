//! The colour tags of the mods' texts (`shared::markup`), drawn as the parts of a text.

use bevy::prelude::*;
use shared::markup::{spans, Tint};

/// The colour `tint` draws in.
pub fn tint_color(tint: Tint) -> Color {
    let [r, g, b] = tint.rgb();
    Color::srgb_u8(r, g, b)
}

/// Spawns the parts of `text` under `parent`, a `Text` left empty, each a `TextSpan` in `font`,
/// in the colour of its tag or in `color`. Returns false, spawning nothing, when `text` has no
/// tag: the caller then shows it whole.
pub fn spawn_spans(
    commands: &mut Commands,
    parent: Entity,
    text: &str,
    font: &TextFont,
    color: Color,
) -> bool {
    let parts = spans(text);
    if parts.iter().all(|(_, tint)| tint.is_none()) {
        return false;
    }
    for (part, tint) in parts {
        commands.spawn((
            TextSpan::new(part),
            font.clone(),
            TextColor(tint.map_or(color, tint_color)),
            ChildOf(parent),
        ));
    }
    true
}
