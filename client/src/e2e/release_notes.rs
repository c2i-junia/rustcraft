//! The notes of the version in the About tab of the settings: the page of a release, the
//! changes of a nightly, or a line that says a build of the sources has none.

use accesskit::Role;
use bevy::prelude::*;

use super::harness::{Harness, SCREEN};
use super::helpers::main_menu;
use super::locator::Locator as L;
use crate::ui::menus::home::current_build_label;
use crate::ui::menus::settings::about::{ReleaseNotes, ThisRelease};

/// A page as `cargo xtask release` writes it: a title, a date, sections and a list.
const PAGE: &str = "# Rustcraft 0.26\n\nReleased on 2026-12-03.\n\n## Changes\n\n\
                    - A first change, with a `command`.\n- A second change.\n";

/// Opens the About tab from the version of the main menu, with `release` as the game's.
fn open_about(h: &mut Harness, release: ThisRelease) {
    h.world_mut().insert_resource(release);
    h.click_when_ready(&L::role(Role::Button, &current_build_label()));
    h.wait_for(&L::role_lang(Role::TabPanel, "settings.tab.about"), SCREEN);
    h.frames(2);
}

/// Back to the main menu from the settings.
fn close_settings(h: &mut Harness) {
    h.press(KeyCode::Escape);
    h.wait_for(&L::lang("home.singleplayer"), SCREEN);
}

/// How many texts the list of the notes holds, at any depth.
fn texts_in_notes(h: &mut Harness) -> usize {
    let world = h.world_mut();
    let list = world
        .query_filtered::<Entity, With<ReleaseNotes>>()
        .single(world)
        .expect("one list of notes");
    let mut count = 0;
    let mut stack = vec![list];
    while let Some(entity) = stack.pop() {
        if world.get::<Text>(entity).is_some() {
            count += 1;
        }
        if let Some(children) = world.get::<Children>(entity) {
            stack.extend(children.iter());
        }
    }
    count
}

/// A stable build shows the page of its version under a heading that names it, a nightly the
/// changes since the last release under its own, and a build without notes says it has none,
/// with no empty list.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_about_tab_shows_the_notes_of_the_version_or_says_there_are_none() {
    let mut h = main_menu();

    open_about(
        &mut h,
        ThisRelease {
            version: "0.26.0".into(),
            nightly: false,
            notes: Some(PAGE.into()),
        },
    );
    assert!(h.is_visible(&L::lang("settings.about.notes")));
    assert!(h.is_visible(&L::marker::<ReleaseNotes>()));
    // the page's own title is left out, its sections and items are drawn
    assert!(texts_in_notes(&mut h) >= 3);
    h.snapshot("notes");
    h.assert_layout_sane();
    close_settings(&mut h);

    open_about(
        &mut h,
        ThisRelease {
            version: "0.27.0-nightly.20261210".into(),
            nightly: true,
            notes: Some("- A change of the night.\n".into()),
        },
    );
    assert!(h.is_visible(&L::lang("settings.about.notes_nightly")));
    assert!(texts_in_notes(&mut h) >= 1);
    h.assert_layout_sane();
    close_settings(&mut h);

    open_about(
        &mut h,
        ThisRelease {
            version: "0.26.0".into(),
            nightly: false,
            notes: None,
        },
    );
    assert!(h.is_visible(&L::lang("settings.about.no_notes")));
    assert!(h.find(&L::marker::<ReleaseNotes>()).is_empty());
    h.assert_layout_sane();
}
