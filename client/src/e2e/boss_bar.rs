//! The bar of a boss a mod shows, on a server running the pack of the server's tests `bossroom`
//! (`server/tests/fixtures/packs/bossroom/`, built by `just build-mods bossroom`): its round
//! starts in a saved room, its Stumpling appears, and its bar shows at the top of the screen,
//! its title in the language of the game and its gauge full, in the Braise's ember. Saved with
//! `UI_SNAPSHOTS=1` as `boss_bar`.

use std::path::Path;

use bevy::input::keyboard::KeyCode;
use shared::messages::BossBarColour;

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::helpers::is_in;
use super::locator::Locator as L;
use super::seed::GameFolder;
use super::waiting_room::spawn_pack_server_at;
use crate::state::GameState;
use crate::ui::hud::boss::ModBossBar;

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_bar_of_the_boss_of_a_mod_shows_its_title_and_its_health() {
    let pack =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/tests/fixtures/packs/bossroom");
    let addr = spawn_pack_server_at("bossroom", pack, &[]);
    let folder =
        GameFolder::new().with_servers(&[("Boss room", &format!("127.0.0.1:{}", addr.port()))]);
    let mut h = Harness::start(folder, Options::default());
    h.wait_for(&L::text("Multiplayer"), STARTUP);
    h.click(&L::text("Multiplayer"));
    h.join_server_card("Boss room");
    h.wait_until("the game", SERVER, |w| is_in(w, GameState::Game));

    // alone and ready: the round starts 3 s later, and the bar of its boss shows
    h.wait_for(&L::text("[G] Ready"), SERVER);
    h.press(KeyCode::KeyG);
    h.wait_until("the bar of the boss", SERVER, |w| {
        w.resource::<ModBossBar>().0.is_some()
    });
    let bar = h.world().resource::<ModBossBar>().0.clone().unwrap();
    assert_eq!(bar.title.key, "mob.Stumpling");
    assert_eq!((bar.fraction, bar.colour), (1.0, BossBarColour::Braise));
    assert!(bar.music, "the music of the bosses plays");
    h.wait_for(&L::text("Stumpling"), SERVER);
    // the room drawn around the player, and the boss in it
    h.frames(30);
    h.snapshot("boss_bar");
}
