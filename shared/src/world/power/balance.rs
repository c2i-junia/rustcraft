//! The balance of a network for one tick (`docs/rfcs/electricity.md`, "The balance"): what each
//! producer gives, each consumer gets and each battery takes or gives, in integer millijoules,
//! so that none is made or lost: produced = consumed + charged, and the free energy nobody used
//! is lost, reported as such.
//!
//! The free producers (sun, wind, water) give first; then the shore, through the ship plugs
//! (`docs/rfcs/electricity-aboard.md`, A11), whose energy unused waits in their buffers; the
//! generators burn only for what is left to cover. The shore and the generators also charge the
//! batteries with what they can take. Only once every producer gives all it offers do the
//! batteries give; if the network is still short, every consumer gets the same share of what it
//! wants (its satisfaction).

/// What a network has this tick, each list in node order: what each free producer, each ship
/// plug and each generator offers, what each consumer wants, and what each battery can take and
/// give.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Supply {
    pub free: Vec<u64>,
    pub shore: Vec<u64>,
    pub fuel: Vec<u64>,
    pub wants: Vec<u64>,
    pub can_take: Vec<u64>,
    pub can_give: Vec<u64>,
}

/// What moved: per producer, consumer and battery, in the order of `Supply`, and the free
/// energy lost.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flow {
    pub free_used: Vec<u64>,
    pub shore_used: Vec<u64>,
    pub fuel_used: Vec<u64>,
    pub got: Vec<u64>,
    pub charged: Vec<u64>,
    pub discharged: Vec<u64>,
    pub lost: u64,
}

impl Flow {
    /// What the consumers got of what they wanted, in thousandths: 1000 when nothing is wanted.
    pub fn satisfaction_permille(&self, wants: &[u64]) -> u16 {
        let wanted: u128 = wants.iter().map(|&want| u128::from(want)).sum();
        if wanted == 0 {
            return 1000;
        }
        let got: u128 = self.got.iter().map(|&got| u128::from(got)).sum();
        (got * 1000 / wanted).min(1000) as u16
    }
}

/// The flow of a network that has `supply` this tick.
pub fn balance(supply: &Supply) -> Flow {
    let sum = |values: &[u64]| values.iter().sum::<u64>();
    let free = sum(&supply.free);
    let shore = sum(&supply.shore);
    let fuel = sum(&supply.fuel);
    let offered = free + shore + fuel;
    let wanted = sum(&supply.wants);
    let room = sum(&supply.can_take);
    let stored = sum(&supply.can_give);
    if offered >= wanted {
        let charge = (offered - wanted).min(room);
        let from_free = free.min(wanted + charge);
        let from_shore = shore.min(wanted + charge - from_free);
        Flow {
            free_used: share(from_free, &supply.free),
            shore_used: share(from_shore, &supply.shore),
            fuel_used: share(wanted + charge - from_free - from_shore, &supply.fuel),
            got: supply.wants.clone(),
            charged: share(charge, &supply.can_take),
            discharged: vec![0; supply.can_give.len()],
            lost: free - from_free,
        }
    } else {
        let give = (wanted - offered).min(stored);
        Flow {
            free_used: supply.free.clone(),
            shore_used: supply.shore.clone(),
            fuel_used: supply.fuel.clone(),
            got: share(offered + give, &supply.wants),
            charged: vec![0; supply.can_take.len()],
            discharged: share(give, &supply.can_give),
            lost: 0,
        }
    }
}

/// `total` split in proportion to `caps` by the largest remainder, ties to the first: the
/// shares add up to `total`, each at most its cap. `total` must not exceed the sum of `caps`.
pub fn share(total: u64, caps: &[u64]) -> Vec<u64> {
    let sum: u128 = caps.iter().map(|&cap| u128::from(cap)).sum();
    debug_assert!(
        u128::from(total) <= sum,
        "share: {total} over the caps {sum}"
    );
    if total == 0 || sum == 0 {
        return vec![0; caps.len()];
    }
    let total = u128::from(total);
    let mut shares = Vec::with_capacity(caps.len());
    let mut remainders = Vec::with_capacity(caps.len());
    for (index, &cap) in caps.iter().enumerate() {
        let exact = total * u128::from(cap);
        shares.push((exact / sum) as u64);
        remainders.push((exact % sum, index));
    }
    let left = (total - shares.iter().map(|&s| u128::from(s)).sum::<u128>()) as usize;
    // the largest remainders first, the first of equal ones first; only a share whose exact
    // value is not whole has a remainder, so none goes over its cap
    remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for &(_, index) in remainders.iter().take(left) {
        shares[index] += 1;
    }
    shares
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    /// A random list of up to `most` values, some of them nothing.
    fn values(rng: &mut StdRng, most: usize) -> Vec<u64> {
        let len = rng.gen_range(0..=most);
        (0..len)
            .map(|_| {
                if rng.gen_bool(0.2) {
                    0
                } else {
                    rng.gen_range(1..200_000)
                }
            })
            .collect()
    }

    fn supply(rng: &mut StdRng) -> Supply {
        let can_take = values(rng, 6);
        let can_give = can_take.iter().map(|_| rng.gen_range(0..200_000)).collect();
        Supply {
            free: values(rng, 6),
            shore: values(rng, 3),
            fuel: values(rng, 6),
            wants: values(rng, 8),
            can_take,
            can_give,
        }
    }

    /// Random networks, the same at each run.
    fn random_supplies() -> impl Iterator<Item = Supply> {
        let mut rng = StdRng::seed_from_u64(7);
        (0..1000).map(move |_| supply(&mut rng))
    }

    fn sum(values: &[u64]) -> u64 {
        values.iter().sum()
    }

    fn within(shares: &[u64], caps: &[u64]) -> bool {
        shares.len() == caps.len() && shares.iter().zip(caps).all(|(s, c)| s <= c)
    }

    #[test]
    fn no_millijoule_is_made_or_lost_over_random_networks() {
        for supply in random_supplies() {
            let flow = balance(&supply);
            assert_eq!(
                sum(&flow.free_used)
                    + sum(&flow.shore_used)
                    + sum(&flow.fuel_used)
                    + sum(&flow.discharged),
                sum(&flow.got) + sum(&flow.charged),
                "{supply:?} {flow:?}"
            );
            assert_eq!(sum(&supply.free), sum(&flow.free_used) + flow.lost);
            assert!(within(&flow.free_used, &supply.free));
            assert!(within(&flow.shore_used, &supply.shore));
            assert!(within(&flow.fuel_used, &supply.fuel));
            assert!(within(&flow.got, &supply.wants));
            assert!(within(&flow.charged, &supply.can_take));
            assert!(within(&flow.discharged, &supply.can_give));
        }
    }

    #[test]
    fn every_consumer_gets_the_same_share_of_its_want_when_power_is_short() {
        let mut short = 0;
        for supply in random_supplies() {
            let flow = balance(&supply);
            let (wanted, got) = (sum(&supply.wants), sum(&flow.got));
            if got >= wanted {
                continue;
            }
            short += 1;
            for (k, &want) in supply.wants.iter().enumerate() {
                let fair = u128::from(want) * u128::from(got);
                let given = u128::from(flow.got[k]) * u128::from(wanted);
                assert!(
                    fair.abs_diff(given) < u128::from(wanted),
                    "{supply:?} {flow:?}"
                );
            }
        }
        assert!(short > 0, "some networks are short");
    }

    #[test]
    fn free_producers_give_before_generators_burn() {
        let mut covered = 0;
        for mut supply in random_supplies() {
            supply.can_take.iter_mut().for_each(|room| *room = 0);
            if sum(&supply.free) < sum(&supply.wants) {
                continue;
            }
            covered += 1;
            let flow = balance(&supply);
            assert_eq!(sum(&flow.shore_used), 0, "{supply:?} {flow:?}");
            assert_eq!(sum(&flow.fuel_used), 0, "{supply:?} {flow:?}");
        }
        assert!(covered > 0);
    }

    /// The bug caught: a ship plugged into the shore that burns its tank for what the shore
    /// could give (`docs/rfcs/electricity-aboard.md`, A11), or whose panels' energy is lost
    /// while it draws on the shore.
    #[test]
    fn the_shore_gives_after_the_free_producers_and_before_the_generators_burn() {
        let (mut shore_used, mut fuel_used) = (0, 0);
        for supply in random_supplies() {
            let flow = balance(&supply);
            if sum(&flow.shore_used) > 0 {
                shore_used += 1;
                assert_eq!(flow.free_used, supply.free, "{supply:?} {flow:?}");
            }
            if sum(&flow.fuel_used) > 0 {
                fuel_used += 1;
                assert_eq!(flow.shore_used, supply.shore, "{supply:?} {flow:?}");
            }
        }
        assert!(shore_used > 0 && fuel_used > 0);
    }

    #[test]
    fn generators_charge_the_batteries_with_what_is_left() {
        let supply = Supply {
            free: vec![],
            shore: vec![],
            fuel: vec![5_000, 3_000],
            wants: vec![2_000],
            can_take: vec![1_000, 0, 4_000],
            can_give: vec![0, 0, 0],
        };
        let flow = balance(&supply);
        assert!(sum(&flow.charged) > 0);
        assert_eq!(flow.got, supply.wants);
        // what the batteries took came from the generators, beyond what was used
        assert_eq!(
            sum(&flow.fuel_used),
            sum(&supply.wants) + sum(&flow.charged)
        );
        for supply in random_supplies() {
            let flow = balance(&supply);
            let offered = sum(&supply.free) + sum(&supply.shore) + sum(&supply.fuel);
            let left = offered.saturating_sub(sum(&supply.wants));
            assert_eq!(sum(&flow.charged), left.min(sum(&supply.can_take)));
        }
    }

    #[test]
    fn batteries_discharge_only_once_every_producer_gives_all() {
        let mut discharged = 0;
        for supply in random_supplies() {
            let flow = balance(&supply);
            if sum(&flow.discharged) == 0 {
                continue;
            }
            discharged += 1;
            assert_eq!(flow.free_used, supply.free);
            assert_eq!(flow.shore_used, supply.shore);
            assert_eq!(flow.fuel_used, supply.fuel);
            assert_eq!(sum(&flow.charged), 0);
        }
        assert!(discharged > 0);
    }

    #[test]
    fn batteries_share_in_proportion_to_their_room() {
        let supply = Supply {
            fuel: vec![100_000],
            can_take: vec![10_000, 30_000, 60_000, 0],
            can_give: vec![0; 4],
            ..Default::default()
        };
        let flow = balance(&supply);
        // all of it fits: each takes what it can
        assert_eq!(flow.charged, supply.can_take);
        let supply = Supply {
            fuel: vec![50_000],
            ..supply
        };
        let flow = balance(&supply);
        assert_eq!(sum(&flow.charged), 50_000);
        assert_eq!(flow.charged[1], 3 * flow.charged[0]);
        assert_eq!(flow.charged[2], 6 * flow.charged[0]);
        assert_eq!(flow.charged[3], 0, "a full battery takes nothing");
    }

    #[test]
    fn batteries_share_in_proportion_to_what_they_can_give() {
        let supply = Supply {
            wants: vec![40_000],
            can_take: vec![0; 3],
            can_give: vec![20_000, 0, 60_000],
            ..Default::default()
        };
        let flow = balance(&supply);
        assert_eq!(flow.got, supply.wants);
        assert_eq!(flow.discharged[2], 3 * flow.discharged[0]);
        assert_eq!(flow.discharged[1], 0, "an empty battery gives nothing");
    }

    #[test]
    fn a_share_never_exceeds_its_cap_and_adds_up() {
        let mut rng = StdRng::seed_from_u64(11);
        for _ in 0..1000 {
            let caps = values(&mut rng, 12);
            let total = rng.gen_range(0..=sum(&caps));
            let shares = share(total, &caps);
            assert_eq!(sum(&shares), total, "{caps:?}");
            assert!(within(&shares, &caps), "{caps:?} {shares:?}");
        }
        // ties go to the first
        assert_eq!(share(1, &[1, 1, 1]), vec![1, 0, 0]);
        assert!(share(0, &[]).is_empty());
    }

    #[test]
    fn the_satisfaction_is_what_the_consumers_got_of_what_they_wanted() {
        let supply = Supply {
            fuel: vec![1_000],
            wants: vec![1_000, 3_000],
            ..Default::default()
        };
        let flow = balance(&supply);
        assert_eq!(flow.satisfaction_permille(&supply.wants), 250);
        let idle = Supply::default();
        assert_eq!(balance(&idle).satisfaction_permille(&idle.wants), 1000);
    }
}
