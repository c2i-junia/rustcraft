use super::course::{Feat, Leap, ROWS};
use super::physics::{self, Act};
use super::*;

fn floor_at(circuit: &Circuit, at: [i32; 3]) -> bool {
    matches!(
        circuit.cells.get(&at),
        Some(Block::Floor | Block::Edge | Block::Pad | Block::Gold | Block::Wall)
    )
}

/// The columns of a gap are empty along the floor's rows, from its floor to well over the
/// highest a runner flies: nothing to land on that the tests did not count.
fn assert_empty(circuit: &Circuit, from: [i32; 3], gap: i32) {
    for x in from[0] + 1..=from[0] + gap {
        for y in from[1] - 8..=from[1] + 6 {
            for z in ROWS[0]..=ROWS[1] {
                assert!(
                    !circuit.cells.contains_key(&[x, y, z]),
                    "{}: a block at {:?} in the gap off {:?}",
                    circuit.id,
                    [x, y, z],
                    from
                );
            }
        }
    }
}

#[test]
fn every_leap_of_every_circuit_is_within_reach_and_lands_on_a_floor() {
    for circuit in circuits() {
        for feat in &circuit.feats {
            let Feat::Leap {
                from,
                gap,
                rise,
                leap,
            } = *feat
            else {
                continue;
            };
            assert!(
                gap <= leap.max_gap(rise),
                "{}: the gap of {gap} off {from:?} is beyond a {leap:?} ({})",
                circuit.id,
                leap.max_gap(rise)
            );
            let landing = [from[0] + gap + 1, from[1] + rise, 0];
            assert!(
                floor_at(&circuit, landing),
                "{}: nothing to land on at {landing:?}",
                circuit.id
            );
            assert_empty(&circuit, from, gap);
        }
    }
}

#[test]
fn the_harder_leaps_ask_more_than_the_plain_ones() {
    // each leap of a circuit asks for its move: a gap a sprint clears is no dash's
    assert!(Leap::Sprint.max_gap(0) < Leap::AirJump.max_gap(0));
    assert!(Leap::Sprint.max_gap(0) <= Leap::Long.max_gap(0));
    assert!(Leap::AirJump.max_gap(0) < Leap::Dash.max_gap(0));
    for circuit in circuits() {
        for feat in &circuit.feats {
            if let Feat::Leap {
                gap,
                rise,
                leap: Leap::Dash,
                from,
            } = *feat
            {
                assert!(
                    gap > Leap::AirJump.max_gap(rise),
                    "{}: the dash off {from:?} is an air jump's",
                    circuit.id
                );
            }
        }
    }
}

#[test]
fn every_wall_is_climbed_by_a_mantle_and_every_chimney_by_its_kicks() {
    for circuit in circuits() {
        for feat in &circuit.feats {
            match feat {
                Feat::Mantle { at, rise } => {
                    assert!(physics::mantles(*rise), "{}: wall at {at:?}", circuit.id);
                }
                Feat::Chimney { floor, steps } => {
                    for step in steps {
                        assert!(
                            *step as f32 <= physics::chimney_step(),
                            "{}: a step of {step} in the chimney at {floor:?}",
                            circuit.id
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

#[test]
fn a_chain_is_crossed_with_its_kills_and_never_without() {
    let bound = physics::reach_without_kills();
    for circuit in circuits() {
        for feat in &circuit.feats {
            let Feat::Chain { from, chain } = feat else {
                continue;
            };
            // too wide for every move at once, with no kill
            assert!(
                chain.gap as f32 > bound,
                "{}: the chain off {from:?} ({}) is crossed with no kill ({bound})",
                circuit.id,
                chain.gap
            );
            // the reference flight, slower than the game's, strikes each target and lands
            let (plan, _) = physics::chain_plan(chain.targets.len());
            let points = physics::fly(physics::CHAIN_SLACK, &plan, 0.0);
            let reach = physics::landing(&points, 0.0).expect("the flight lands");
            assert!(reach >= chain.gap as f32 + physics::BODY_WIDTH / 2.0);
            for &(x, y) in &chain.targets {
                let feet = [x, y + 0.1, 0.5];
                let struck = points.windows(2).any(|pair| {
                    let centre = |p: &physics::Point| [p.x, p.y + 0.9, 0.5];
                    runs_into(centre(&pair[0]), centre(&pair[1]), feet)
                });
                assert!(
                    struck,
                    "{}: a target of the chain off {from:?} is missed",
                    circuit.id
                );
            }
            // without its kills, the same flight falls short
            let unkilled: Vec<(f32, Act)> = plan
                .iter()
                .copied()
                .filter(|(_, act)| *act != Act::Kill)
                .collect();
            let short = physics::fly(1.0, &unkilled, 0.0);
            let reach = physics::landing(&short, 0.0).unwrap_or(f32::MAX);
            assert!(reach < chain.gap as f32);
            let landing = [from[0] + chain.gap + 1, from[1], 0];
            assert!(floor_at(&circuit, landing), "{}: {landing:?}", circuit.id);
            assert_empty(&circuit, *from, chain.gap);
        }
    }
}

#[test]
fn a_dash_through_a_hanging_target_strikes_it() {
    let points = physics::fly(physics::CHAIN_SLACK, &Leap::Dash.plan(), 0.0);
    for circuit in circuits() {
        for feat in &circuit.feats {
            let Feat::Leap {
                from,
                leap: Leap::Dash,
                ..
            } = *feat
            else {
                continue;
            };
            let edge = (from[0] + 1) as f32;
            let base = (from[1] + 1) as f32;
            let hanging: Vec<&Target> = circuit
                .targets
                .iter()
                .filter(|t| t.kind == TargetKind::Hanging)
                .filter(|t| t.feet[0] > edge && t.feet[0] < edge + 12.0)
                .collect();
            for target in hanging {
                let struck = points.windows(2).any(|pair| {
                    let centre = |p: &physics::Point| [edge + p.x, base + p.y + 0.9, 0.5];
                    runs_into(centre(&pair[0]), centre(&pair[1]), target.feet)
                });
                assert!(struck, "{}: the target at {:?}", circuit.id, target.feet);
            }
        }
    }
}

#[test]
fn every_target_stands_in_the_air_of_a_section_with_a_gate() {
    for circuit in circuits() {
        for section in 0..circuit.sections() {
            assert!(
                circuit.section_targets(section).next().is_some(),
                "{}: section {section} has no target",
                circuit.id
            );
        }
        for target in &circuit.targets {
            assert!(target.section < circuit.sections());
            let [x, y, z] = target.feet;
            let (x, z) = (x.floor() as i32, z.floor() as i32);
            for dy in 0..2 {
                let cell = [x, y.floor() as i32 + dy, z];
                assert!(
                    !circuit.cells.contains_key(&cell),
                    "{}: the target at {:?} stands in a block",
                    circuit.id,
                    target.feet
                );
            }
            if target.kind == TargetKind::Runway {
                let under = [x, y.floor() as i32 - 1, z];
                assert!(
                    floor_at(&circuit, under),
                    "{}: {:?}",
                    circuit.id,
                    target.feet
                );
            }
        }
    }
}

#[test]
fn each_section_ends_on_a_closed_gate_and_a_checkpoint_after_it() {
    for circuit in circuits() {
        assert_eq!(circuit.pads.len(), circuit.sections() + 1);
        assert_eq!(circuit.lowest.len(), circuit.sections());
        for (section, gate) in circuit.gates.iter().enumerate() {
            let (from, to) = gate.panes();
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    assert_eq!(circuit.cells.get(&[gate.x, y, z]), Some(&Block::Gate));
                }
            }
            let next = circuit.pads[section + 1];
            assert!(
                next.xs[0] > gate.x,
                "{}: the checkpoint after the gate",
                circuit.id
            );
            assert!(circuit.pads[section].xs[1] < gate.x);
        }
        // a runner standing on a checkpoint is in its zone, and in no other
        for (index, pad) in circuit.pads.iter().enumerate() {
            let zones: Vec<usize> = (0..circuit.pads.len())
                .filter(|&other| circuit.pads[other].holds(pad.top()))
                .collect();
            assert_eq!(zones, vec![index]);
        }
    }
}

#[test]
fn a_clean_run_of_each_circuit_lasts_a_sprint_of_half_a_minute_or_so() {
    // the game's brief: an aerial course of 25 to 45 seconds
    for circuit in circuits() {
        assert!(
            (25.0..=45.0).contains(&circuit.par_secs),
            "{}: {} s",
            circuit.id,
            circuit.par_secs
        );
    }
}

#[test]
fn the_medals_are_harder_the_better_and_the_ember_takes_a_clean_run() {
    for circuit in circuits() {
        let medals = medals(&circuit);
        assert!(medals.0.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(medals.0[0] as f32 >= circuit.par_secs * 1000.0);
    }
}

#[test]
fn the_lanes_and_the_box_never_touch() {
    let map = Map::new();
    let regions = map.regions();
    for (i, a) in regions.iter().enumerate() {
        for b in &regions[i + 1..] {
            let apart = (0..3).any(|axis| a.1[axis] < b.0[axis] || b.1[axis] < a.0[axis]);
            assert!(apart, "{a:?} and {b:?} overlap");
        }
    }
}

#[test]
fn every_lane_of_the_map_holds_its_circuit() {
    let map = Map::new();
    let count = map.circuits.len();
    for (index, circuit) in map.circuits.iter().enumerate() {
        for lane in [0, LANES - 1] {
            let o = lane_origin(index, lane, count);
            for (&[x, y, z], &block) in circuit.cells.iter().step_by(7) {
                assert_eq!(
                    map.cell(x + o[0], y + o[1], z + o[2]),
                    Cell::Block(block),
                    "{} lane {lane}",
                    circuit.id
                );
                assert!(map.surface(x + o[0], z + o[2]).is_some_and(|top| top >= y));
            }
        }
    }
    // the floor of the box, where the players wait
    let [x, y, z] = WAITING_SPAWN;
    assert_eq!(map.cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
}

#[test]
fn a_section_clears_with_its_last_target_and_a_fall_stands_them_again() {
    let circuit = &circuits()[0];
    let mut lane = Lane::new(7, 0, circuit);
    let first: Vec<usize> = circuit.section_targets(0).collect();
    let (last, before) = first.split_last().unwrap();
    for &index in before {
        let strike = lane.strike(circuit, index).unwrap();
        assert!(!strike.cleared);
    }
    assert!(!lane.counts(circuit, 1));
    // the last one opens the gate, once
    assert_eq!(
        lane.strike(circuit, *last),
        Some(Strike {
            section: 0,
            cleared: true
        })
    );
    assert_eq!(lane.strike(circuit, *last), None);
    assert!(lane.counts(circuit, 1));
    assert!(!lane.counts(circuit, circuit.sections()));
    // a target of the next section down, then a fall from checkpoint 1: it stands again, the
    // first section stays clear
    let second = circuit.section_targets(1).next().unwrap();
    lane.strike(circuit, second);
    assert_eq!(lane.fall(circuit, 1), Vec::<usize>::new());
    assert_eq!(lane.targets[second], Standing::Pending);
    assert!(lane.cleared(circuit, 0));
    // a fall from the start closes the first gate again
    assert_eq!(lane.fall(circuit, 0), vec![0]);
    assert!(!lane.counts(circuit, 1));
}

#[test]
fn the_finish_counts_only_with_every_target_down() {
    let circuit = &circuits()[1];
    let mut lane = Lane::new(1, 0, circuit);
    let finish = circuit.sections();
    for index in 0..circuit.targets.len() {
        assert!(!lane.counts(circuit, finish));
        lane.strike(circuit, index);
    }
    assert!(lane.counts(circuit, finish));
    assert_eq!(lane.count().0, lane.count().1);
}

#[test]
fn each_runner_has_its_lane_and_its_checkpoints_only_there() {
    let circuits = circuits();
    let circuit = &circuits[2];
    let mut lanes = vec![Lane::new(10, 0, circuit), Lane::new(20, 1, circuit)];
    for index in circuit.section_targets(0).collect::<Vec<_>>() {
        lanes[1].strike(circuit, index);
    }
    let round = Round {
        circuit,
        index: 2,
        circuits: circuits.len(),
        lanes: &lanes,
        medals: medals(circuit),
    };
    let starts = round.start_positions(2);
    assert_ne!(starts[0], starts[1]);
    assert_eq!(round.lane_respawn(0, 0), starts[0]);
    assert_eq!(round.lane_respawn(1, 0), starts[1]);
    // the first checkpoint of each lane: it counts for the runner who cleared its section,
    // in its own lane only
    let first = round.lane_respawn(1, 1);
    assert_eq!(round.checkpoint_of(20, first), Some(1));
    assert_eq!(round.checkpoint_of(10, round.lane_respawn(0, 1)), None);
    assert_eq!(round.checkpoint_of(10, first), None);
    assert_eq!(round.checkpoint_of(20, starts[1]), Some(0));
    // a fall under the section, in any lane
    let [x, y, z] = first;
    assert!(!round.fallen([x, y, z], 1));
    assert!(round.fallen([x, y - 20.0, z], 1));
}

#[test]
fn a_runner_runs_into_a_target_in_its_way_and_never_one_aside() {
    let feet = [10.5, 65.0, 0.5];
    // a dash crosses more than a block a tick, through the target
    assert!(runs_into([9.0, 65.9, 0.5], [11.5, 65.9, 0.5], feet));
    assert!(runs_into([8.0, 66.5, 0.6], [9.8, 66.5, 0.6], feet));
    // beside it, under it, or short of it
    assert!(!runs_into([9.0, 65.9, 3.5], [12.0, 65.9, 3.5], feet));
    assert!(!runs_into([9.0, 62.0, 0.5], [12.0, 62.0, 0.5], feet));
    assert!(!runs_into([5.0, 65.9, 0.5], [7.0, 65.9, 0.5], feet));
}
