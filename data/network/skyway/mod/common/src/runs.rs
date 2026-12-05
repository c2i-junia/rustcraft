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
            normal: 897,
            expert: 749,
        },
        Reference {
            map: 0xdae99285531e72b1,
            normal: 860,
            expert: 727,
        },
        Reference {
            map: 0x2ccf7ae45cfc4846,
            normal: 830,
            expert: 729,
        },
    ],
    [
        Reference {
            map: 0xd2de6b84926b0730,
            normal: 618,
            expert: 576,
        },
        Reference {
            map: 0xf8e968523a19e68a,
            normal: 788,
            expert: 493,
        },
        Reference {
            map: 0x0b05f1884f4514e3,
            normal: 821,
            expert: 744,
        },
    ],
    [
        Reference {
            map: 0x3fee91e5f420881d,
            normal: 757,
            expert: 620,
        },
        Reference {
            map: 0x90bc9394a54ccb9b,
            normal: 798,
            expert: 661,
        },
        Reference {
            map: 0x572401232d4cb44e,
            normal: 884,
            expert: 503,
        },
    ],
];
