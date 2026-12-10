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
            map: 0x6a3676a28b3c58df,
            normal: 440,
            expert: 434,
        },
        Reference {
            map: 0x39a8b0d778257803,
            normal: 471,
            expert: 395,
        },
        Reference {
            map: 0x4c869e383a5af145,
            normal: 442,
            expert: 383,
        },
    ],
    [
        Reference {
            map: 0x1c3adb78cc6e5402,
            normal: 893,
            expert: 743,
        },
        Reference {
            map: 0x0fb97146bd05dcf7,
            normal: 856,
            expert: 727,
        },
        Reference {
            map: 0x3e4ccbbf393b0f20,
            normal: 826,
            expert: 729,
        },
    ],
    [
        Reference {
            map: 0xdf213be4b1158246,
            normal: 722,
            expert: 626,
        },
        Reference {
            map: 0x89ea027b0552296f,
            normal: 810,
            expert: 762,
        },
        Reference {
            map: 0x9025cbbbd0a83122,
            normal: 777,
            expert: 618,
        },
    ],
    [
        Reference {
            map: 0x3d1bc9159649cc5b,
            normal: 756,
            expert: 619,
        },
        Reference {
            map: 0xb7976c34a37dcec7,
            normal: 797,
            expert: 659,
        },
        Reference {
            map: 0x4377389e3e99d8b3,
            normal: 879,
            expert: 503,
        },
    ],
];

/// Each module's of the advanced route, by stage: the hash of its map and the inputs each line's
/// run took (the normal run's again for a module with no expert line).
pub const ADVANCED_REFERENCES: [Reference; 13] = [
    Reference {
        map: 0x263f658ad662e337,
        normal: 499,
        expert: 475,
    },
    Reference {
        map: 0x8f1d772e32dfc685,
        normal: 1303,
        expert: 1065,
    },
    Reference {
        map: 0x6b17c0ba88d82ea6,
        normal: 1223,
        expert: 1102,
    },
    Reference {
        map: 0xe7027b5e6b42fcde,
        normal: 1192,
        expert: 1053,
    },
    Reference {
        map: 0x61a912152a0b4034,
        normal: 1287,
        expert: 1287,
    },
    Reference {
        map: 0x884871353a9a0e62,
        normal: 880,
        expert: 611,
    },
    Reference {
        map: 0xbcef2741f2c69494,
        normal: 1286,
        expert: 1014,
    },
    Reference {
        map: 0xc07ab8a161798d89,
        normal: 1267,
        expert: 1003,
    },
    Reference {
        map: 0xee54ee71156a686e,
        normal: 1503,
        expert: 1183,
    },
    Reference {
        map: 0x6b257448046c3874,
        normal: 1478,
        expert: 1478,
    },
    Reference {
        map: 0x7e29a9dfe5c41c1e,
        normal: 908,
        expert: 793,
    },
    Reference {
        map: 0x57704584158d2ff6,
        normal: 1449,
        expert: 1234,
    },
    Reference {
        map: 0x49f5061724a16576,
        normal: 1320,
        expert: 1104,
    },
];
