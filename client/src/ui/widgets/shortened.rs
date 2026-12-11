//! A text cut to the room its box leaves it, ending with an ellipsis: a name that never wraps nor
//! pushes out what stands beside it.

use bevy::prelude::*;

/// What ends a text cut to its box.
const ELLIPSIS: char = '\u{2026}';

/// On a `Text` that stays on one line (`LineBreak::NoWrap`) and does not shrink, alone in a box
/// that does: the whole text, of which it shows as much as the box has room for.
#[derive(Component)]
pub struct Shortened {
    pub full: String,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, shorten.run_if(any_with_component::<Shortened>));
}

/// Cuts each text to its box. The layout says how wide the text is and how wide its box: a text
/// too wide loses the letters that do not fit, and a letter more until it does.
fn shorten(
    mut texts: Query<(&mut Text, &Shortened, &ComputedNode, &ChildOf)>,
    boxes: Query<&ComputedNode>,
) {
    for (mut text, shortened, node, parent) in &mut texts {
        let Ok(holder) = boxes.get(parent.parent()) else {
            continue;
        };
        let (width, room) = (node.size().x, holder.size().x);
        if width <= 0.0 || room <= 0.0 || width <= room + 0.5 {
            continue;
        }
        let shown = text.0.trim_end_matches(ELLIPSIS).chars().count();
        if shown <= 1 {
            continue;
        }
        let fits = (shown as f32 * room / width).floor() as usize;
        let keep = fits.saturating_sub(1).clamp(1, shown - 1);
        let mut cut: String = shortened.full.chars().take(keep).collect();
        cut.push(ELLIPSIS);
        text.0 = cut;
    }
}
