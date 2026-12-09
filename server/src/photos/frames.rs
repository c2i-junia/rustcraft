//! The rectangle a print spans when it is hung on a photo frame: the free frames around it, on
//! its wall, facing its way.

use bevy::math::IVec3;
use shared::world::photos::{wall_right, HungPhoto, PhotoId, MAX_SPAN};
use shared::world::BlockDirection;

/// The print `id` hung on the frame `clicked`, facing `facing`: it spans the free frames joined
/// to it on its wall (`free` tells a frame of the same facing that holds no print) when they make
/// a whole rectangle of `MAX_SPAN` by `MAX_SPAN` at most, else that frame alone.
pub fn hang(
    id: PhotoId,
    clicked: IVec3,
    facing: BlockDirection,
    free: impl Fn(IVec3) -> bool,
) -> HungPhoto {
    let right = wall_right(facing);
    let alone = HungPhoto {
        id,
        at: clicked,
        facing,
        width: 1,
        height: 1,
    };
    // The frames joined to the clicked one, as steps (across, up) from it, within reach
    let reach = i32::from(MAX_SPAN);
    let mut joined: Vec<(i32, i32)> = vec![(0, 0)];
    let mut next = 0;
    while next < joined.len() {
        let (across, up) = joined[next];
        next += 1;
        for (da, du) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let step = (across + da, up + du);
            if step.0.abs() >= reach || step.1.abs() >= reach || joined.contains(&step) {
                continue;
            }
            if free(clicked + right * step.0 + IVec3::Y * step.1) {
                joined.push(step);
                if joined.len() > usize::from(MAX_SPAN) * usize::from(MAX_SPAN) {
                    return alone;
                }
            }
        }
    }
    let (min_a, max_a) = (
        joined.iter().map(|s| s.0).min().unwrap_or(0),
        joined.iter().map(|s| s.0).max().unwrap_or(0),
    );
    let (min_u, max_u) = (
        joined.iter().map(|s| s.1).min().unwrap_or(0),
        joined.iter().map(|s| s.1).max().unwrap_or(0),
    );
    let (width, height) = (max_a - min_a + 1, max_u - min_u + 1);
    let whole = joined.len() as i32 == width * height;
    if !whole || width > reach || height > reach {
        return alone;
    }
    HungPhoto {
        id,
        at: clicked + right * min_a + IVec3::Y * min_u,
        facing,
        width: width as u8,
        height: height as u8,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// The frames of a wall facing north (-Z), from (x0, y0) for `width` by `height`, seen from
    /// the front: who faces the wall has -X on its right.
    fn wall(x0: i32, y0: i32, width: i32, height: i32) -> HashSet<IVec3> {
        (0..width)
            .flat_map(|dx| (0..height).map(move |dy| IVec3::new(x0 - dx, y0 + dy, 0)))
            .collect()
    }

    #[test]
    fn a_print_spans_the_whole_rectangle_of_free_frames_around_the_one_clicked() {
        let frames = wall(10, 64, 3, 2);
        // the middle of the top row
        let hung = hang(1, IVec3::new(9, 65, 0), BlockDirection::Front, |cell| {
            frames.contains(&cell)
        });
        assert_eq!((hung.width, hung.height), (3, 2));
        let cells: HashSet<IVec3> = hung.cells().collect();
        assert_eq!(cells, frames);
        // the anchor is the lower left one, seen from the front
        assert_eq!(hung.at, IVec3::new(10, 64, 0));
    }

    #[test]
    fn frames_that_make_no_rectangle_hold_a_print_each() {
        // An L: three in a row and one over the first
        let mut frames = wall(10, 64, 3, 1);
        frames.insert(IVec3::new(10, 65, 0));
        let hung = hang(1, IVec3::new(9, 64, 0), BlockDirection::Front, |cell| {
            frames.contains(&cell)
        });
        assert_eq!(
            (hung.width, hung.height, hung.at),
            (1, 1, IVec3::new(9, 64, 0))
        );
    }

    #[test]
    fn a_wall_of_frames_wider_than_a_print_spans_holds_a_print_each() {
        let frames = wall(0, 64, i32::from(MAX_SPAN) + 2, 1);
        let hung = hang(1, IVec3::new(-1, 64, 0), BlockDirection::Front, |cell| {
            frames.contains(&cell)
        });
        assert_eq!((hung.width, hung.height), (1, 1));
    }
}
