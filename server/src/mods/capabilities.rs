//! What the mods of a pack may ask of the server, from the `capabilities` of its `pack.toml`
//! (`PackManifest::capabilities`).
//!
//! A manifest with no capabilities, or one that lists the umbrella `gameplay` (every pack of
//! the game and of the official network so far), is unrestricted, as every pack was before
//! capabilities. A manifest that lists capabilities without `gameplay` grants exactly those:
//! the privileged interfaces it lacks (`bots`, `ghosts`, `network`) refuse its calls
//! (`HostState::granted`).

use std::collections::BTreeSet;
use std::path::Path;

use shared::content::PackManifest;

/// The bots: players with no connection the mod adds and moves.
pub const BOTS: &str = "bots";
/// The ghosts: recordings of players, played back.
pub const GHOSTS: &str = "ghosts";
/// The official network: the hub, its queues, results and saved ghosts.
pub const NETWORK: &str = "network";
/// The legacy capability that grants every other one.
pub const GAMEPLAY: &str = "gameplay";

/// What the mods of a pack may ask of the server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackCapabilities {
    /// The capabilities granted; `None` grants every one.
    granted: Option<BTreeSet<String>>,
}

impl PackCapabilities {
    /// Every capability.
    pub fn unrestricted() -> Self {
        Self::default()
    }

    /// The capabilities of the list of a manifest: every one when it is empty or names
    /// `gameplay`, else exactly those it names.
    pub fn from_list<S: AsRef<str>>(list: &[S]) -> Self {
        if list.is_empty() || list.iter().any(|name| name.as_ref() == GAMEPLAY) {
            return Self::unrestricted();
        }
        Self {
            granted: Some(list.iter().map(|name| name.as_ref().to_string()).collect()),
        }
    }

    /// The capabilities of `manifest`.
    pub fn of_manifest(manifest: &PackManifest) -> Self {
        Self::from_list(&manifest.capabilities)
    }

    /// The capabilities of the pack in `dir`, from its manifest: every one when it has none.
    /// A manifest that cannot be read is warned of and grants every one, as the pack loaded
    /// before capabilities did (the packs' screen and the content tell of the broken file).
    pub fn of_pack_dir(pack: &str, dir: &Path) -> Self {
        match PackManifest::load_or_synthesize(dir) {
            Ok(manifest) => Self::of_manifest(&manifest),
            Err(err) => {
                bevy::log::warn!(
                    "[{pack}] its manifest cannot be read ({err}): its mods are unrestricted"
                );
                Self::unrestricted()
            }
        }
    }

    /// Whether the manifest restricts the pack to the capabilities it lists.
    pub fn is_restricted(&self) -> bool {
        self.granted.is_some()
    }

    /// Whether the pack may use `capability`.
    pub fn allows(&self, capability: &str) -> bool {
        self.granted
            .as_ref()
            .is_none_or(|granted| granted.contains(capability))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The capabilities a pack's manifest can grant, its legacy umbrella `gameplay` and its
    /// `worldgen` aside.
    const KNOWN: [&str; 9] = [
        "world", "players", "mobs", BOTS, GHOSTS, NETWORK, "scenery", "rules", "maps",
    ];

    #[test]
    fn no_capabilities_or_gameplay_allow_everything() {
        for caps in [
            PackCapabilities::unrestricted(),
            PackCapabilities::from_list::<&str>(&[]),
            PackCapabilities::from_list(&["worldgen", "gameplay"]),
        ] {
            assert!(!caps.is_restricted());
            for capability in KNOWN {
                assert!(caps.allows(capability), "{capability}");
            }
        }
    }

    #[test]
    fn a_restricted_pack_has_what_it_lists_and_no_privileged_interface_it_does_not() {
        let caps = PackCapabilities::from_list(&["world", "players", "bots"]);
        assert!(caps.is_restricted());
        assert!(caps.allows("world"));
        assert!(caps.allows("players"));
        assert!(caps.allows(BOTS));
        assert!(!caps.allows(GHOSTS));
        assert!(!caps.allows(NETWORK));
        assert!(!caps.allows("mobs"));

        let worldgen_only = PackCapabilities::from_list(&["worldgen"]);
        for privileged in [BOTS, GHOSTS, NETWORK] {
            assert!(!worldgen_only.allows(privileged), "{privileged}");
        }
    }

    /// The privileged interfaces are the gameplay mods' (bots, ghosts, the network): a pack
    /// whose only mod is a worldgen one (Space) may list `worldgen` alone.
    #[test]
    fn the_packs_of_the_game_and_of_the_network_with_a_gameplay_mod_stay_unrestricted() {
        let root = shared::paths::source_assets();
        let mut seen = 0;
        for group in [root.join("content"), shared::paths::network_folder(&root)] {
            let Ok(folders) = std::fs::read_dir(group) else {
                continue;
            };
            for folder in folders.flatten() {
                let dir = folder.path();
                if !dir.join(shared::content::manifest::PACK_FILE).exists()
                    || !dir.join("mod/gameplay").is_dir()
                {
                    continue;
                }
                let manifest = PackManifest::load_or_synthesize(&dir).unwrap();
                let caps = PackCapabilities::of_manifest(&manifest);
                for privileged in [BOTS, GHOSTS, NETWORK] {
                    assert!(caps.allows(privileged), "{} {privileged}", dir.display());
                }
                seen += 1;
            }
        }
        assert!(
            seen > 0,
            "no pack with a gameplay mod under {}",
            root.display()
        );
    }
}
