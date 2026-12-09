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
            map: 0xd7e4de8fb6ce4006,
            normal: 722,
            expert: 626,
        },
        Reference {
            map: 0x1ca310cf1b223250,
            normal: 810,
            expert: 762,
        },
        Reference {
            map: 0x868137f2411aaa57,
            normal: 777,
            expert: 618,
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

/// Each module's of the advanced route, by stage: the hash of its map and the inputs each line's
/// run took (the normal run's again for a module with no expert line).
pub const ADVANCED_REFERENCES: [Reference; 13] = [
    Reference {
        map: 0xbc1d6c78924695b0,
        normal: 499,
        expert: 475,
    },
    Reference {
        map: 0x6dcad2eeefaf3170,
        normal: 1303,
        expert: 1065,
    },
    Reference {
        map: 0xc00c738ae6c15109,
        normal: 1223,
        expert: 1102,
    },
    Reference {
        map: 0x3ec9b8971e0aaa92,
        normal: 1192,
        expert: 1053,
    },
    Reference {
        map: 0x8391227ab9f72b4e,
        normal: 1287,
        expert: 1287,
    },
    Reference {
        map: 0x6ac1b048e9ed322d,
        normal: 880,
        expert: 611,
    },
    Reference {
        map: 0x8af3470712a6bdf6,
        normal: 1286,
        expert: 1014,
    },
    Reference {
        map: 0x5f772b1090c01f2a,
        normal: 1267,
        expert: 1003,
    },
    Reference {
        map: 0x3c3c5b609cfbdab4,
        normal: 1503,
        expert: 1183,
    },
    Reference {
        map: 0x977b217174ea95da,
        normal: 1478,
        expert: 1478,
    },
    Reference {
        map: 0x988fe4dcb6909859,
        normal: 908,
        expert: 793,
    },
    Reference {
        map: 0x6c5c43f05a7f3464,
        normal: 1449,
        expert: 1234,
    },
    Reference {
        map: 0xc8754154aa2f6f29,
        normal: 1320,
        expert: 1104,
    },
];
