//! A discreet toast as each agent ends: its title, how it ended, and where it worked from the
//! player ("40 m north"), from the place its work was told at (`Thread::site`).

use std::collections::HashMap;

use bevy::prelude::*;
use shared::claude::{ThreadId, ThreadState, MAIN_THREAD};

use super::threads::ClaudeThreads;
use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::widgets::toast::{show_toast_with_key, ToastKey, ToastKind};

/// Closer than this, a site is where the player stands.
const NEAR: f32 = 6.0;

/// The toast of an agent that ended, with its thread (which the end-to-end tests read).
#[derive(Component)]
pub struct AgentEndedToast(#[cfg_attr(not(test), allow(dead_code))] pub ThreadId);

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        notify_ends
            .after(super::receive_news)
            .run_if(in_state(GameState::Game)),
    );
}

/// Where `site` is from `from`, in words: "40 m north", or that it is right there.
pub fn where_words(from: Vec3, site: Vec3) -> String {
    let way = Vec2::new(site.x - from.x, site.z - from.z);
    let distance = way.length();
    if distance < NEAR {
        return tr("claude.where.here").to_string();
    }
    // from the north (-z), clockwise
    let bearing = way.x.atan2(-way.y).to_degrees().rem_euclid(360.0);
    let ways = ["n", "ne", "e", "se", "s", "sw", "w", "nw"];
    let way = ways[((bearing / 45.0).round() as usize) % ways.len()];
    trf(
        "claude.where.away",
        &[
            ("distance", &(distance.round() as i64)),
            ("way", &tr(&format!("claude.where.{way}"))),
        ],
    )
}

/// Shows a toast for each agent that ended since the last frame.
fn notify_ends(
    threads: Res<ClaudeThreads>,
    mut seen: Local<HashMap<ThreadId, ThreadState>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    if !threads.is_changed() {
        return;
    }
    for thread in threads
        .iter()
        .filter(|thread| thread.head.id != MAIN_THREAD)
    {
        let state = thread.head.state;
        let before = seen.insert(thread.head.id, state);
        if before != Some(ThreadState::Working) || state == ThreadState::Working {
            continue;
        }
        let (how, kind) = match state {
            ThreadState::Failed => (tr("claude.state.failed"), ToastKind::Error),
            ThreadState::Stopped => (tr("claude.state.stopped"), ToastKind::Info),
            _ => (tr("claude.state.done"), ToastKind::Info),
        };
        let place = thread
            .site()
            .zip(player.single().ok())
            .map(|(site, player)| where_words(player.translation, site));
        let detail = match place {
            Some(place) => format!("{how} · {place}"),
            None => how.to_string(),
        };
        let font: Handle<Font> = assets.load(FONT_PATH);
        let toast = show_toast_with_key(
            &mut commands,
            &thread.head.title,
            ToastKey {
                detail: Some(&detail),
                key: None,
                glyph_font: assets.load(MONO_FONT_PATH),
            },
            kind,
            font,
        );
        commands
            .entity(toast)
            .insert(AgentEndedToast(thread.head.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_told_by_its_way_from_the_player_and_its_distance() {
        let player = Vec3::new(10.0, 64.0, 10.0);
        let ways = [
            (Vec3::new(10.0, 64.0, -30.0), "n"),
            (Vec3::new(50.0, 70.0, 10.0), "e"),
            (Vec3::new(10.0, 64.0, 50.0), "s"),
            (Vec3::new(-30.0, 64.0, 10.0), "w"),
            (Vec3::new(40.0, 64.0, -20.0), "ne"),
            (Vec3::new(-20.0, 64.0, 40.0), "sw"),
        ];
        for (site, way) in ways {
            let words = where_words(player, site);
            let way = tr(&format!("claude.where.{way}")).to_string();
            assert!(words.contains(&way), "{words} / {way}");
            assert!(words.contains(char::is_numeric), "{words}");
        }
        let close = where_words(player, player + Vec3::new(1.0, 20.0, 1.0));
        assert_eq!(close, tr("claude.where.here"));
    }
}
