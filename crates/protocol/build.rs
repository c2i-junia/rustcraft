//! Counts the files of `changes/` into `PROTOCOL_ID` and hashes their names into
//! `PROTOCOL_HASH` (`src/version.rs`), so that no branch edits a number by hand.

use std::{env, fs, path::PathBuf};

// the functions of the status are for the crate, not for the script
#[allow(dead_code)]
#[path = "src/version.rs"]
mod version;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/version.rs");
    // a folder: Cargo runs the script again when a file is added to it, removed or edited
    println!("cargo:rerun-if-changed=changes");

    let folder =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo")).join("changes");
    let names: Vec<String> = fs::read_dir(&folder)
        .unwrap_or_else(|err| panic!("{}: {err}", folder.display()))
        .map(|entry| {
            entry
                .expect("an entry of changes/")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name != version::README)
        .collect();
    let version = version::ProtocolVersion::of_changes(&names)
        .unwrap_or_else(|err| panic!("{}: {err}", folder.display()));

    let generated = format!(
        "/// The number of the network protocol, as players and operators read it: the baseline of\n\
         /// `crates/protocol/changes/` plus one per change added since. It is never written by\n\
         /// hand: a change of a network message, or of an enum sent in one, adds a file to that\n\
         /// folder (its `README.md`). The hub announces it in its well-known document. Two peers\n\
         /// do not compare it alone: see [`PROTOCOL_HASH`].\n\
         pub const PROTOCOL_ID: u64 = {id};\n\
         \n\
         /// The hash of the names of the changes of the protocol: what netcode is given as its\n\
         /// protocol id, so that a client and a server of different builds refuse to talk\n\
         /// instead of misreading each other, even when two branches reached the same\n\
         /// [`PROTOCOL_ID`] with different changes.\n\
         pub const PROTOCOL_HASH: u64 = {hash:#018x};\n",
        id = version.id,
        hash = version.hash,
    );
    let out =
        PathBuf::from(env::var_os("OUT_DIR").expect("set by Cargo")).join("protocol_version.rs");
    fs::write(&out, generated).unwrap_or_else(|err| panic!("{}: {err}", out.display()));
}
