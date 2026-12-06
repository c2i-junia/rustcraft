//! The times of the reference runs of the modules, written by `server/tests/skyway_runs.rs`
//! (`UPDATE_RUNS=1`), which replays them: do not edit by hand.

use crate::Reference;

/// The length of an input of a run, in ms.
pub const RUN_TICK_MS: u64 = 16;

/// Each module's, by section and variant: the hash of its map and the inputs each line's
/// run took.
pub const REFERENCES: [[Reference; 3]; 4] = [
    [
        Reference {
            map: 0x8ffea3b46d8de7a6,
            normal: 440,
            expert: 434,
        },
        Reference {
            map: 0x5d41e17994e7f690,
            normal: 471,
            expert: 395,
        },
        Reference {
            map: 0x47952c41968f17c2,
            normal: 442,
            expert: 383,
        },
    ],
    [
        Reference {
            map: 0x0d4816ddc3b11913,
            normal: 893,
            expert: 743,
        },
        Reference {
            map: 0xdae99285531e72b1,
            normal: 856,
            expert: 727,
        },
        Reference {
            map: 0x2ccf7ae45cfc4846,
            normal: 826,
            expert: 729,
        },
    ],
    [
        Reference {
            map: 0x62e6175e0d0bcb88,
            normal: 618,
            expert: 575,
        },
        Reference {
            map: 0x8d477406ab16ac1c,
            normal: 787,
            expert: 492,
        },
        Reference {
            map: 0x13b37f97b1817649,
            normal: 821,
            expert: 743,
        },
    ],
    [
        Reference {
            map: 0x3fee91e5f420881d,
            normal: 756,
            expert: 619,
        },
        Reference {
            map: 0x90bc9394a54ccb9b,
            normal: 797,
            expert: 659,
        },
        Reference {
            map: 0x572401232d4cb44e,
            normal: 879,
            expert: 503,
        },
    ],
];
