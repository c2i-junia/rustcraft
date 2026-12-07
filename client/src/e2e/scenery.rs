//! The scenery of the mods (`scenery`): a floating label, by day and by night; a portal film
//! of each style; and a villager marked as used with a right click, aimed at, its hint under the
//! crosshair; and the veil over the screen of a player standing in a film. The scenery is set as
//! the server would send it. Saved with `UI_SNAPSHOTS=1` as `label_day`, `label_night`,
//! `film_<style>`, `npc_aimed` and `film_veil`.

use bevy::input::keyboard::KeyCode;
use bevy::prelude::*;
use shared::messages::{
    FilmStyle, InteractMark, LangText, PortalFilm, SceneryChange, SceneryLabel,
};
use shared::world::{ItemId, ItemStack, MobKind};

use super::game::{enter_world, slot};
use super::harness::{Harness, SERVER};
use super::mobs::{animals, look_at, look_at_the_ground_ahead, right_click};
use super::seed::GameFolder;
use super::shaders::hour;
use crate::camera::CameraController;
use crate::mob::Mob;
use crate::scenery::films::FilmSheet;
use crate::scenery::labels::LabelSprite;
use crate::scenery::marks::{AimedMark, HintKey, HintPrompt, MarkCue, MarkTarget};
use crate::scenery::Scenery;
use crate::world::time::ClientTime;

fn lang(key: &str) -> LangText {
    LangText {
        key: key.to_string(),
        args: Vec::new(),
    }
}

fn apply(h: &mut Harness, changes: Vec<SceneryChange>) {
    h.world_mut().resource_mut::<Scenery>().apply(changes);
}

/// The eye of the camera, and the way it looks flat.
fn eye(h: &mut Harness) -> (Vec3, Vec3) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<&GlobalTransform, With<CameraController>>()
        .single(world)
        .unwrap();
    let ahead = camera.forward().as_vec3().with_y(0.0).normalize();
    (camera.translation(), ahead)
}

/// A world whose player holds a spawn egg of a farmer.
fn folder() -> GameFolder {
    GameFolder::new()
        .with_peaceful_world("Scenery")
        .with_player("Scenery", "Tester", |player| {
            let stack = ItemStack {
                item_id: ItemId::FarmerSpawnEgg,
                item_type: ItemId::FarmerSpawnEgg.get_default_type(),
                nb: 1,
            };
            player.inventory.inner.insert(0, stack);
        })
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_label_floats_and_a_film_of_each_style_fills_its_portal() {
    let mut h = enter_world(folder(), "Scenery");
    h.hide_the_view_model();
    h.frames(30);
    let (from, ahead) = eye(&mut h);
    let side = ahead.cross(Vec3::Y);

    // a title over the land, gold, with its line under it
    let at = from + ahead * 16.0 + Vec3::Y * 4.0;
    let label = SceneryLabel {
        pos: at,
        text: lang("Replica"),
        color: 0xFFC14D,
        size: 2.5,
        max_distance: 128.0,
        subtitle: Some(lang("2-8 players")),
    };
    apply(
        &mut h,
        vec![SceneryChange::Label {
            id: "lobby/replica".into(),
            label: Some(label),
        }],
    );
    h.wait_until("the label", SERVER, |w| {
        w.try_query::<&LabelSprite>()
            .is_some_and(|mut q| q.iter(w).count() == 1)
    });
    look_at(&mut h, at);
    h.world_mut().resource_mut::<ClientTime>().0 = hour(0.7);
    h.frames(20);
    h.snapshot("label_day");
    h.world_mut().resource_mut::<ClientTime>().0 = hour(0.25);
    h.frames(20);
    h.snapshot("label_night");
    apply(
        &mut h,
        vec![SceneryChange::Label {
            id: "lobby/replica".into(),
            label: None,
        }],
    );

    // a film standing across the way, 4 by 5 blocks, 7 blocks ahead, in each style
    h.world_mut().resource_mut::<ClientTime>().0 = hour(0.7);
    let centre = from + ahead * 7.0 + Vec3::Y * 1.0;
    let (min, max) = (
        centre - side * 2.0 - Vec3::Y * 2.5 - ahead * 0.1,
        centre + side * 2.0 + Vec3::Y * 2.5 + ahead * 0.1,
    );
    look_at(&mut h, centre);
    let colours = [
        (FilmStyle::Ember, 0xFF6A1A),
        (FilmStyle::Frost, 0x5FE1FF),
        (FilmStyle::Aurora, 0x3DFFB0),
        (FilmStyle::Verdant, 0x7BE05A),
        (FilmStyle::Prism, 0xC59BFF),
        (FilmStyle::Abyss, 0x6A3DFF),
        (FilmStyle::Storm, 0x7FA8FF),
        (FilmStyle::Gold, 0xFFC14D),
    ];
    for (style, color) in colours {
        let film = PortalFilm {
            min: min.min(max),
            max: min.max(max),
            color,
            style,
        };
        apply(
            &mut h,
            vec![SceneryChange::Film {
                id: "lobby/gate".into(),
                film: Some(film),
            }],
        );
        h.wait_until("the film", SERVER, |w| {
            w.try_query::<&FilmSheet>()
                .is_some_and(|mut q| q.iter(w).any(|sheet| sheet.film.style == style))
        });
        // its motes out about it
        h.frames(40);
        h.snapshot(&format!("film_{}", format!("{style:?}").to_lowercase()));
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_marked_villager_aimed_at_glows_and_says_what_a_right_click_does() {
    let mut h = enter_world(folder(), "Scenery");
    h.wait_until("the egg", SERVER, |w| {
        slot(w, 0) == Some((ItemId::FarmerSpawnEgg, 1))
    });
    look_at_the_ground_ahead(&mut h);
    h.press(KeyCode::Digit1);
    h.frames(2);
    right_click(&mut h);
    h.wait_until("the farmer", SERVER, |w| {
        animals(w).iter().any(|&(kind, _)| kind == MobKind::Farmer)
    });
    let world = h.world_mut();
    let (id, at) = world
        .query::<(&Mob, &Transform)>()
        .iter(world)
        .find(|(mob, _)| mob.kind == MobKind::Farmer)
        .map(|(mob, at)| (mob.id, at.translation))
        .unwrap();
    let mark = InteractMark {
        prompt: lang("Talk"),
        color: 0x5FE1FF,
    };
    apply(
        &mut h,
        vec![SceneryChange::MobMark {
            mob: id,
            mark: Some(mark),
        }],
    );
    h.wait_until("its cue", SERVER, |w| {
        w.try_query::<&MarkCue>()
            .is_some_and(|mut q| q.iter(w).any(|cue| cue.target == MarkTarget::Mob(id)))
    });
    // the crosshair on it, followed as it wanders
    let farmer = |h: &mut Harness| {
        let world = h.world_mut();
        world
            .query::<(&Mob, &Transform)>()
            .iter(world)
            .find(|(mob, _)| mob.id == id)
            .map(|(_, at)| at.translation)
    };
    // until the hint of the aim shows: the farmer walks on the clock of the server, off the
    // crosshair between two frames of a loaded client, which aims at it again
    let start = std::time::Instant::now();
    loop {
        let aimed = h.world().resource::<AimedMark>().0.clone();
        let hint = {
            let world = h.world_mut();
            world
                .query_filtered::<(), With<HintKey>>()
                .iter(world)
                .count()
                == 1
        };
        if aimed.is_some_and(|(target, _)| target == MarkTarget::Mob(id)) && hint {
            break;
        }
        assert!(start.elapsed() < SERVER, "the farmer never aimed at");
        let at = farmer(&mut h).unwrap_or(at);
        look_at(&mut h, at);
        h.frames(2);
    }
    let world = h.world_mut();
    let key = world
        .query_filtered::<&Text, With<HintKey>>()
        .single(world)
        .unwrap()
        .0
        .clone();
    let prompt = world
        .query_filtered::<&TextSpan, With<HintPrompt>>()
        .single(world)
        .unwrap()
        .0
        .clone();
    assert_eq!(key + &prompt, "[Right click] Talk");
    h.snapshot("npc_aimed");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn standing_in_a_film_veils_the_screen_in_its_colour_until_one_steps_out() {
    use crate::player::CurrentPlayerMarker;
    use crate::scenery::veil::{PortalVeil, VeilScreen};
    use shared::players::Player;

    let mut h = enter_world(folder(), "Scenery");
    h.hide_the_view_model();
    h.frames(30);
    let at = {
        let world = h.world_mut();
        world
            .query_filtered::<&Player, With<CurrentPlayerMarker>>()
            .single(world)
            .unwrap()
            .position
    };
    // A gate of the Abyss's style across the player, 4 wide and 5 tall, as an islet's portal of
    // the lobby with a player waiting in its frame
    let film = PortalFilm {
        min: at - Vec3::new(2.0, 1.5, 0.05),
        max: at + Vec3::new(2.0, 3.5, 0.05),
        color: 0x6A3DFF,
        style: FilmStyle::Abyss,
    };
    apply(
        &mut h,
        vec![SceneryChange::Film {
            id: "lobby/gate".into(),
            film: Some(film),
        }],
    );
    h.wait_until("the veil risen", SERVER, |w| {
        w.resource::<PortalVeil>().intensity >= 1.0
    });
    let shown = |h: &mut Harness| {
        let world = h.world_mut();
        world
            .query_filtered::<&Visibility, With<VeilScreen>>()
            .single(world)
            .is_ok_and(|v| *v != Visibility::Hidden)
    };
    assert!(shown(&mut h));
    assert_eq!(
        h.world().resource::<PortalVeil>().look,
        Some((0x6A3DFF, FilmStyle::Abyss))
    );
    h.snapshot("film_veil");
    // The portal gone, as if stepped out of: it falls in a quarter of a second
    apply(
        &mut h,
        vec![SceneryChange::Film {
            id: "lobby/gate".into(),
            film: None,
        }],
    );
    h.wait_until("the veil gone", SERVER, |w| {
        w.resource::<PortalVeil>().intensity == 0.0
    });
    h.frames(2);
    assert!(!shown(&mut h));
}
