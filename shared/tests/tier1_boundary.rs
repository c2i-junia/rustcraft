//! The Tier-1 boundary audit (`docs/FEATURES.md`): the core engine files must not learn about
//! more features than they already do. This test counts, in a few watched core files, the
//! mentions of feature names that belong to Tier 2 or Tier 3 (case-insensitive substrings), and
//! fails when a count goes above its ceiling.
//!
//! The ceilings are today's counts: the known leaks pass, a new one is caught. When a feature is
//! extracted out of a core file, lower its ceiling to the new count. `--nocapture` prints the
//! table of the counts:
//!
//! ```text
//! cargo test -p shared --test tier1_boundary -- --nocapture
//! ```
//!
//! It reads the files with `std` alone, so it needs no dependency of the crate.

use std::fs;
use std::path::Path;

/// The feature names watched, lowercase.
const TOKENS: [&str; 5] = ["abyss", "veil", "zipline", "spell", "bedwars"];

/// The watched core files, relative to the root of the repository, with the most mentions of
/// each of `TOKENS` (in that order) they may hold.
const WATCHED: &[(&str, [usize; 5])] = &[
    ("shared/src/world/chunk.rs", [0, 0, 0, 0, 0]),
    ("shared/src/world/chunk_map.rs", [0, 0, 11, 0, 0]),
    ("shared/src/messages/auth.rs", [0, 0, 0, 0, 0]),
    ("shared/src/codec.rs", [0, 0, 0, 0, 0]),
    // netcode v2 routes the zipline and spell messages to their channel
    ("shared/src/channels.rs", [0, 0, 1, 2, 0]),
    ("client/src/world/rendering/render.rs", [2, 0, 0, 0, 0]),
    ("client/src/world/rendering/meshing.rs", [0, 0, 0, 0, 0]),
    ("crates/rc_audio/src/playback.rs", [3, 0, 0, 0, 0]),
];

/// How many times each of `TOKENS` occurs in `text`, ignoring case.
fn count_tokens(text: &str) -> [usize; 5] {
    let lower = text.to_lowercase();
    TOKENS.map(|token| lower.matches(token).count())
}

#[test]
fn tier1_files_leak_no_more_features() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the shared crate is in the repository");

    println!(
        "{:<40} {}",
        "Tier-1 file",
        TOKENS.map(|t| format!("{t:>8}")).join("")
    );
    let mut over = Vec::new();
    for (file, ceilings) in WATCHED {
        let text = fs::read_to_string(root.join(file))
            .unwrap_or_else(|error| panic!("{file} cannot be read: {error}"));
        let counts = count_tokens(&text);
        let cells: Vec<String> = counts
            .iter()
            .zip(ceilings)
            .map(|(count, ceiling)| format!("{:>8}", format!("{count}/{ceiling}")))
            .collect();
        println!("{file:<40} {}", cells.join(""));
        for ((token, count), ceiling) in TOKENS.iter().zip(counts).zip(ceilings) {
            if count > *ceiling {
                over.push(format!(
                    "{file}: `{token}` {count} times (ceiling {ceiling})"
                ));
            }
        }
    }

    assert!(
        over.is_empty(),
        "feature names leaked into Tier-1 files (docs/FEATURES.md); move the code to its \
         feature module, or raise the ceiling with a reason:\n{}",
        over.join("\n")
    );
}

#[test]
fn counting_ignores_case_and_counts_each_mention() {
    assert_eq!(count_tokens("Abyss abyss ABYSS_DEPTH"), [3, 0, 0, 0, 0]);
    assert_eq!(count_tokens("spells spell zipline_cable"), [0, 0, 1, 2, 0]);
}
