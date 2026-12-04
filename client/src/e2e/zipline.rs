//! A zipline strung by hand: a zipline cable used on a post, then on another one, links them; the
//! server sends the line to the client, which draws its cable between the two posts.

use bevy::input::{mouse::MouseButtonInput, ButtonState};
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowEvent};
use shared::players::Player;
use shared::world::{BlockId, ItemId, Zipline};

use super::game::{enter_world, slot};
use super::harness::{Harness, SCREEN, SERVER};
use super::seed::GameFolder;
use crate::player::zipline::CablePiece;
use crate::player::CurrentPlayerMarker;
use crate::world::ClientWorldMap;

/// A command of the probe's mod (`e2e::seed::GameFolder::with_probe`): clears a box 2 to 4
/// blocks north of its author, and stands two posts there, 4 blocks apart, 2 over its feet.
const POSTS: &str =
    "/probe fill -3 1 -4 3 4 -2 air -2 2 -3 -2 2 -3 zipline_post 2 2 -3 2 2 -3 zipline_post";

fn player(w: &World) -> Player {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().clone()
}

fn cable_pieces(w: &World) -> usize {
    let Some(mut query) = w.try_query_filtered::<&Visibility, With<CablePiece>>() else {
        return 0;
    };
    query
        .iter(w)
        .filter(|visibility| **visibility != Visibility::Hidden)
        .count()
}

fn right_click(h: &mut Harness) {
    for state in [ButtonState::Pressed, ButtonState::Released] {
        let w = h.world_mut();
        let mut windows = w.query_filtered::<Entity, With<PrimaryWindow>>();
        let input = MouseButtonInput {
            button: MouseButton::Right,
            state,
            window: windows.single(w).unwrap(),
        };
        w.write_message(input);
        w.write_message(WindowEvent::MouseButtonInput(input));
        h.frames(5);
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_cable_used_on_two_posts_strings_a_zipline_drawn_between_them() {
    let folder = GameFolder::new()
        .with_peaceful_world("Zipline")
        .with_items("Zipline", "Tester", &[(0, ItemId::ZiplineCable, 3)])
        .with_probe();
    let mut h = enter_world(folder, "Zipline");
    h.wait_until("the cable in the hand", SERVER, |w| {
        slot(w, 0) == Some((ItemId::ZiplineCable, 3))
    });
    h.wait_until("the player on the ground", SERVER, |w| player(w).on_ground);
    h.set_time("day");
    let feet = player(h.world()).position.floor().as_ivec3();
    h.command(POSTS);
    let (west, east) = (feet + IVec3::new(-2, 2, -3), feet + IVec3::new(2, 2, -3));
    h.wait_until("the posts", SERVER, |w| {
        let blocks = &w.resource::<ClientWorldMap>().blocks;
        [west, east]
            .iter()
            .all(|post| blocks.get_block(*post).map(|block| block.id) == Some(BlockId::ZiplinePost))
    });
    assert_eq!(cable_pieces(h.world()), 0);

    for post in [west, east] {
        h.aim_at(post.as_vec3() + Vec3::splat(0.5), post);
        right_click(&mut h);
    }
    h.wait_until("the line on the client", SERVER, |w| {
        let lines: Vec<Zipline> = w
            .resource::<ClientWorldMap>()
            .blocks
            .ziplines()
            .iter()
            .copied()
            .collect();
        lines == [Zipline::new(west, east)]
    });
    // One cable a line: two left
    h.wait_until("a cable spent", SERVER, |w| {
        slot(w, 0) == Some((ItemId::ZiplineCable, 2))
    });
    h.wait_until("the cable drawn", SCREEN, |w| cable_pieces(w) >= 8);
    h.snapshot("strung");
}
