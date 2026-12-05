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
            map: 0x091c8e22fdbd47e6,
            normal: 471,
            expert: 525,
        },
        Reference {
            map: 0x8d7f0bd69b4e5271,
            normal: 442,
            expert: 445,
        },
    ],
    [
        Reference {
            map: 0x05f2eab5346ae6e1,
            normal: 897,
            expert: 975,
        },
        Reference {
            map: 0x5fc9797d2f3e80b7,
            normal: 860,
            expert: 973,
        },
        Reference {
            map: 0x40ceca53cac43f12,
            normal: 830,
            expert: 980,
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
            map: 0x49b37aa7fa7609cf,
            normal: 757,
            expert: 620,
        },
        Reference {
            map: 0x658e85e22a837553,
            normal: 798,
            expert: 661,
        },
        Reference {
            map: 0x97b4f0e505b621f4,
            normal: 908,
            expert: 503,
        },
    ],
];
