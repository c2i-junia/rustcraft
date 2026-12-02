//! The gap of a player to a ghost, as a race shows it at a checkpoint: the ghost's time where
//! the player stands ([`Host::ghost_time_near`]) against the player's own, "+1.2 s" behind it,
//! "-0.4 s" ahead.
//!
//! ```ignore
//! // at a checkpoint, `elapsed` the player's time of the race, `ghost` the friend's ghost
//! if let Some(gap) = ghost::gap_at(ctx.host, ghost, at, elapsed) {
//!     ctx.host.action_bar(player, &gap);
//! }
//! ```

use rustcraft_modapi::ghosts::GhostId;
use rustcraft_modapi::Vec3;

use crate::host::Host;

/// The gap of a player of `player_ms` to a ghost of `ghost_ms` at the same place, to the tenth
/// of a second: "+1.2 s" when the player is behind, "-0.4 s" ahead, "0.0 s" level.
pub fn gap(player_ms: u64, ghost_ms: u64) -> String {
    let behind = player_ms >= ghost_ms;
    let tenths = (player_ms.abs_diff(ghost_ms) + 50) / 100;
    let sign = match (tenths, behind) {
        (0, _) => "",
        (_, true) => "+",
        (_, false) => "-",
    };
    format!("{sign}{}.{} s", tenths / 10, tenths % 10)
}

/// [`gap`] in the colour tags of the side panel and the action bar: red behind, green ahead,
/// white level.
pub fn gap_markup(player_ms: u64, ghost_ms: u64) -> String {
    let text = gap(player_ms, ghost_ms);
    let colour = match text.as_bytes()[0] {
        b'+' => "red",
        b'-' => "green",
        _ => "white",
    };
    format!("{{{colour}}}{text}{{/}}")
}

/// The gap, in colour ([`gap_markup`]), of a player at `at` after `player_ms` of its race to
/// `ghost`, whose time there is that of its sample nearest to `at`; none when the ghost's way
/// passes farther than 8 blocks, or `ghost` is no ghost the server holds.
pub fn gap_at(host: &dyn Host, ghost: GhostId, at: Vec3, player_ms: u64) -> Option<String> {
    let ghost_ms = host.ghost_time_near(ghost, at)?;
    Some(gap_markup(player_ms, u64::from(ghost_ms)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_reads_to_the_tenth_with_its_sign() {
        assert_eq!(gap(61_200, 60_000), "+1.2 s");
        assert_eq!(gap(59_600, 60_000), "-0.4 s");
        assert_eq!(gap(60_049, 60_000), "0.0 s");
        assert_eq!(gap(60_000, 60_050), "-0.1 s");
        assert_eq!(gap(75_000, 60_000), "+15.0 s");
        assert_eq!(gap_markup(61_200, 60_000), "{red}+1.2 s{/}");
        assert_eq!(gap_markup(59_600, 60_000), "{green}-0.4 s{/}");
        assert_eq!(gap_markup(60_000, 60_000), "{white}0.0 s{/}");
    }
}
