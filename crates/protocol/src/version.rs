//! The version of the network protocol, read from the files of `crates/protocol/changes/`: one
//! file per change, so that two branches that change the protocol add two files and never edit
//! the same line. The number players read (`PROTOCOL_ID`) is a count of the files; what two
//! peers compare is the hash of their names (`PROTOCOL_HASH`), which tells apart two branches
//! that each added a different file and so reached the same number.
//!
//! The build script of the crate compiles this file too (`build.rs`), and `tools/xtask` reads it
//! for the generated page `docs/reference/protocol.md`: it uses the standard library only.

/// The file of `changes/` that explains the folder: it is not a change.
pub const README: &str = "README.md";

/// What the name of the baseline starts with: `0001-baseline-<N>.md`, `N` being the
/// `PROTOCOL_ID` of the game when the folder was created.
pub const BASELINE_PREFIX: &str = "0001-baseline-";

/// Whether the file `name` of `changes/` is a change of the protocol: a Markdown file other than
/// the README.
pub fn is_change(name: &str) -> bool {
    name.ends_with(".md") && name != README
}

/// The version of the protocol a build speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtocolVersion {
    /// The number shown to players and operators: the baseline's, plus one per change since.
    pub id: u64,
    /// The hash of the names of the changes: equal only for the same set of changes.
    pub hash: u64,
}

impl ProtocolVersion {
    /// The version of a build whose `changes/` holds the files `names`, in any order; an error
    /// tells what is wrong with the folder.
    pub fn of_changes<S: AsRef<str>>(names: &[S]) -> Result<Self, String> {
        let mut names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
        names.sort_unstable();
        if let Some(pair) = names.windows(2).find(|pair| pair[0] == pair[1]) {
            return Err(format!("the change {} is there twice", pair[0]));
        }
        if let Some(name) = names.iter().find(|name| !is_change(name)) {
            return Err(format!("{name} is not a change: a change is a .md file"));
        }
        let mut baselines = names.iter().filter_map(|name| baseline_of(name));
        let baseline = baselines.next().ok_or_else(|| {
            format!("no baseline: a file named {BASELINE_PREFIX}<number>.md is needed")
        })?;
        if baselines.next().is_some() {
            return Err("more than one baseline".to_string());
        }
        // the baseline is one of the files: a folder with it alone is at its number
        let id = baseline
            .checked_sub(1)
            .and_then(|before| before.checked_add(names.len() as u64))
            .ok_or_else(|| format!("the baseline {baseline} is not a protocol number"))?;
        Ok(Self {
            id,
            hash: hash_of(&names),
        })
    }

    /// Whether a peer of the version `other` reads the messages of this one: the same number
    /// and the same changes. Two branches that each added one change have the same number and
    /// refuse each other.
    pub fn accepts(&self, other: &Self) -> bool {
        self.id == other.id && self.hash == other.hash
    }

    /// The hash folded to the two spare bytes of a status reply (`status::StatusReply::tag`),
    /// never 0: a build from before the hash sends 0 there.
    pub const fn status_tag(&self) -> u16 {
        let hash = self.hash;
        let tag = (hash ^ (hash >> 16) ^ (hash >> 32) ^ (hash >> 48)) as u16;
        if tag == 0 {
            1
        } else {
            tag
        }
    }

    /// Whether a server that answered its status with the number `id` and the tag `tag` is of
    /// this version.
    pub const fn accepts_status(&self, id: u64, tag: u16) -> bool {
        self.id == id && self.status_tag() == tag
    }
}

/// The number in the name of a baseline, or nothing when `name` is not one.
pub fn baseline_of(name: &str) -> Option<u64> {
    name.strip_prefix(BASELINE_PREFIX)?
        .strip_suffix(".md")?
        .parse()
        .ok()
}

/// FNV-1a over the sorted names, each closed by a line feed: stable across machines and
/// versions of the compiler, which `std::hash` does not promise.
fn hash_of(sorted_names: &[&str]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |byte: u8| {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for name in sorted_names {
        name.bytes().for_each(&mut feed);
        feed(b'\n');
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASELINE: &str = "0001-baseline-149.md";

    fn version(names: &[&str]) -> ProtocolVersion {
        ProtocolVersion::of_changes(names).unwrap()
    }

    #[test]
    fn the_baseline_alone_is_at_its_own_number_and_each_change_adds_one() {
        assert_eq!(version(&[BASELINE]).id, 149);
        assert_eq!(version(&[BASELINE, "ender-chest.md"]).id, 150);
        assert_eq!(
            version(&[BASELINE, "ender-chest.md", "party-team-key.md"]).id,
            151
        );
    }

    #[test]
    fn two_branches_with_one_change_each_have_the_same_number_and_refuse_each_other() {
        let ender_chest = version(&[BASELINE, "ender-chest.md"]);
        let party_key = version(&[BASELINE, "party-team-key.md"]);

        assert_eq!(ender_chest.id, party_key.id);
        assert_ne!(ender_chest.hash, party_key.hash);
        assert!(!ender_chest.accepts(&party_key));
        assert!(!party_key.accepts(&ender_chest));
        assert!(!ender_chest.accepts_status(party_key.id, party_key.status_tag()));
    }

    #[test]
    fn a_peer_with_the_same_changes_is_accepted_in_whatever_order_they_are_listed() {
        let here = version(&[BASELINE, "ender-chest.md", "party-team-key.md"]);
        let there = version(&["party-team-key.md", BASELINE, "ender-chest.md"]);

        assert_eq!(here, there);
        assert!(here.accepts(&there));
        assert!(here.accepts_status(there.id, there.status_tag()));
    }

    #[test]
    fn a_peer_one_change_behind_is_refused() {
        let ahead = version(&[BASELINE, "ender-chest.md"]);
        let behind = version(&[BASELINE]);

        assert!(!ahead.accepts(&behind));
        assert!(!behind.accepts_status(ahead.id, ahead.status_tag()));
    }

    #[test]
    fn a_build_from_before_the_hash_is_refused_by_its_status() {
        // it answers with its number and zeros where the tag is
        let now = version(&[BASELINE, "ender-chest.md"]);

        assert!(!now.accepts_status(149, 0));
        assert!(!now.accepts_status(now.id, 0));
        assert_ne!(now.status_tag(), 0);
    }

    #[test]
    fn the_names_are_hashed_whole_not_joined() {
        // "a.md" + "bc.md" must not hash as "ab.md" + "c.md"
        assert_ne!(
            version(&[BASELINE, "a.md", "bc.md"]).hash,
            version(&[BASELINE, "ab.md", "c.md"]).hash
        );
    }

    #[test]
    fn a_folder_that_cannot_be_counted_says_why() {
        let error = |names: &[&str]| ProtocolVersion::of_changes(names).unwrap_err();

        assert!(error(&["ender-chest.md"]).contains("no baseline"));
        assert!(error(&[BASELINE, "0001-baseline-150.md"]).contains("more than one"));
        assert!(error(&[BASELINE, "notes.txt"]).contains("notes.txt"));
        assert!(error(&[BASELINE, README]).contains(README));
        assert!(error(&[BASELINE, "a.md", "a.md"]).contains("twice"));
        assert!(error(&["0001-baseline-0.md"]).contains("not a protocol number"));
    }

    #[test]
    fn the_readme_of_the_folder_is_not_a_change() {
        assert!(is_change("ender-chest.md"));
        assert!(is_change(BASELINE));
        assert!(!is_change(README));
        assert!(!is_change(".gitkeep"));
    }
}
