//! The performance report: on in the Video settings, it records the game; F9 marks a lag, the
//! game menu writes a report, and leaving the world writes another. Off, F9 says so.

use std::path::{Path, PathBuf};

use accesskit::Role;
use bevy::input::keyboard::KeyCode;

use super::game::enter_world;
use super::harness::{SCREEN, SERVER};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::constants::INTERFACE_SETTINGS_PATH;
use crate::i18n::tr;
use crate::perf_report::recorder::Recorder;
use crate::perf_report::REPORTS_FOLDER;

fn reports(folder: &Path) -> Vec<PathBuf> {
    let mut reports: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "txt"))
                .collect()
        })
        .unwrap_or_default();
    reports.sort();
    reports
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_report_records_the_game_and_is_written_from_the_game_menu_and_on_leaving() {
    let folder = GameFolder::new()
        .with_world("Perf")
        .with_file("video.ron", "(perf_report: true)")
        // its button is a tool of the developer mode
        .with_file(
            INTERFACE_SETTINGS_PATH,
            "(hints: Off, developer_mode: true)",
        );
    let mut h = enter_world(folder, "Perf");
    h.wait_until("a second of play recorded", SERVER, |w| {
        w.get_resource::<Recorder>().is_some_and(|r| {
            r.seconds.iter().any(|s| {
                s.state == "Game"
                    && s.minimap.frames > 0
                    && s.server.is_some_and(|server| server.fixed_ticks.is_some())
            })
        })
    });

    h.press(KeyCode::F9);
    h.wait_for(&L::text(tr("perf_report.marked")), SCREEN);

    h.press(KeyCode::Escape);
    h.click(&L::role_lang(Role::Button, "pause.perf_report"));
    let written = h.folder().join(REPORTS_FOLDER);
    h.wait_until("the report written", SERVER, |_| {
        let reports = reports(&written);
        reports.len() == 1 && reports[0].with_extension("json").exists()
    });
    let text = std::fs::read_to_string(&reports(&written)[0]).unwrap();
    for expected in [
        "# Rustcraft performance report",
        "(asked from the game menu)",
        "## Verdict",
        "In game: ",
        "PLAYER MARK",
        "solo world \"Perf\"",
        "## Minimap diagnostics",
        "## Server tick diagnostics",
        "## Timeline",
        "## Integrated server",
        "## Glossary",
    ] {
        assert!(
            text.contains(expected),
            "{expected:?} missing from:\n{text}"
        );
    }
    let data: serde_json::Value = serde_json::from_slice(
        &std::fs::read(reports(&written)[0].with_extension("json")).unwrap(),
    )
    .unwrap();
    assert!(data["seconds"].as_array().unwrap().iter().any(|s| {
        s["in_game"] == true
            && s["minimap"]["frames"].as_u64().unwrap_or(0) > 0
            && s["server"]["fixed_tick"]["n"].as_u64().unwrap_or(0) > 0
    }));
    if std::env::var_os("BENCH_SYSTEMS").is_some() {
        assert!(
            data["names"]
                .as_array()
                .unwrap()
                .iter()
                .any(|name| name == "wgpu.submit"),
            "the renderer submitted work but its wgpu span was absent"
        );
    }
    // the integrated server's loop is measured, and some messages came from it
    assert!(text.contains("ticks/s (20 expected)"), "{text}");
    assert!(text.contains("Messages received by kind:"), "{text}");

    h.click(&L::role_lang(Role::Button, "pause.save_quit"));
    h.wait_for(&L::lang("home.singleplayer"), SERVER);
    h.wait_until("a report written on leaving", SERVER, |_| {
        reports(&written).len() == 2
    });
    let text = std::fs::read_to_string(&reports(&written)[1]).unwrap();
    assert!(text.contains("(left the world)"), "{text}");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn off_the_report_records_nothing_and_its_key_says_where_to_turn_it_on() {
    let mut h = enter_world(GameFolder::new().with_world("Quiet"), "Quiet");
    assert!(!h.world().contains_resource::<Recorder>());
    h.press(KeyCode::F9);
    h.wait_for(&L::text(tr("perf_report.off")), SCREEN);
    assert!(!h.folder().join(REPORTS_FOLDER).exists());
}
