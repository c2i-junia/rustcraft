//! Sums over the daily rows, shared by the admin's overview and the digest: a period's figures,
//! and the commits that made things worse than the one before.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use super::rollup::DailyRow;

/// Below this, a commit is not compared: too little play to tell.
pub const MIN_HOURS: f64 = 0.5;
/// A figure this much worse than the commit before is a regression.
pub const WORSE: f64 = 0.10;

/// The figures of some play, weighted by its hours.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Figures {
    pub hours: f64,
    /// The typical frame, in ms (FPS = 1000 / it).
    pub frame_p50: f64,
    pub frame_p95: f64,
    pub under30_share: f64,
    pub hitches_per_min: f64,
}

/// The figures of `rows`, each weighted by its hours.
pub fn figures<'a>(rows: impl IntoIterator<Item = &'a DailyRow>) -> Figures {
    let mut sum = Figures::default();
    for row in rows {
        let hours = f64::from(row.hours);
        sum.hours += hours;
        sum.frame_p50 += f64::from(row.frame_p50) * hours;
        sum.frame_p95 += f64::from(row.frame_p95) * hours;
        sum.under30_share += f64::from(row.under30_share) * hours;
        sum.hitches_per_min += f64::from(row.hitches_per_min) * hours;
    }
    if sum.hours > 0. {
        sum.frame_p50 /= sum.hours;
        sum.frame_p95 /= sum.hours;
        sum.under30_share /= sum.hours;
        sum.hitches_per_min /= sum.hours;
    }
    sum
}

/// A figure that got worse.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Change {
    /// `frame_p95`, `under30_share` or `hitches_per_min`.
    pub metric: &'static str,
    pub before: f64,
    pub after: f64,
    /// How much worse, as a fraction (0.25 is 25 % worse).
    pub worse: f64,
}

/// A commit worse than the commit played before it, on the same GPUs and kinds of session.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Regression {
    pub against: String,
    pub changes: Vec<Change>,
}

/// A commit's play over a period.
#[derive(Clone, Debug, Serialize)]
pub struct CommitFigures {
    pub commit: String,
    pub first_day: String,
    pub last_day: String,
    #[serde(flatten)]
    pub figures: Figures,
    pub regression: Option<Regression>,
}

/// The figures that got worse from `before` to `after` by more than [`WORSE`]. A share or a rate
/// near zero is compared only once it moved by something that matters.
pub fn changes(before: &Figures, after: &Figures) -> Vec<Change> {
    let pairs = [
        ("frame_p95", before.frame_p95, after.frame_p95, 0.5),
        (
            "under30_share",
            before.under30_share,
            after.under30_share,
            0.01,
        ),
        (
            "hitches_per_min",
            before.hitches_per_min,
            after.hitches_per_min,
            0.05,
        ),
    ];
    pairs
        .into_iter()
        .filter_map(|(metric, before, after, floor)| {
            let worse = if before > 0. {
                after / before - 1.
            } else {
                f64::INFINITY
            };
            (after - before > floor && worse > WORSE).then_some(Change {
                metric,
                before,
                after,
                worse: if worse.is_finite() { worse } else { 1. },
            })
        })
        .collect()
}

/// The figures of `older` and `newer` (in that order) on the GPUs and kinds of session both
/// were played on, each group weighted by `newer`'s hours in it; none when either has less
/// than [`MIN_HOURS`] there.
pub fn matched(newer: &[&DailyRow], older: &[&DailyRow]) -> Option<(Figures, Figures)> {
    let group = |row: &DailyRow| (row.gpu.clone(), row.kind.clone());
    let mut newer_groups: HashMap<(String, String), Vec<&DailyRow>> = HashMap::new();
    for row in newer {
        newer_groups.entry(group(row)).or_default().push(row);
    }
    let mut older_groups: HashMap<(String, String), Vec<&DailyRow>> = HashMap::new();
    for row in older {
        older_groups.entry(group(row)).or_default().push(row);
    }
    let mut before = Figures::default();
    let mut after = Figures::default();
    let mut weight = 0.;
    for (key, newer_rows) in &newer_groups {
        let Some(older_rows) = older_groups.get(key) else {
            continue;
        };
        let (a, b) = (
            figures(newer_rows.iter().copied()),
            figures(older_rows.iter().copied()),
        );
        let w = a.hours;
        weight += w;
        for (sum, one) in [(&mut after, &a), (&mut before, &b)] {
            sum.hours += one.hours;
            sum.frame_p50 += one.frame_p50 * w;
            sum.frame_p95 += one.frame_p95 * w;
            sum.under30_share += one.under30_share * w;
            sum.hitches_per_min += one.hitches_per_min * w;
        }
    }
    if weight <= 0. || after.hours < MIN_HOURS || before.hours < MIN_HOURS {
        return None;
    }
    for sum in [&mut after, &mut before] {
        sum.frame_p50 /= weight;
        sum.frame_p95 /= weight;
        sum.under30_share /= weight;
        sum.hitches_per_min /= weight;
    }
    Some((before, after))
}

/// The commits of `rows` in the order of `first_seen` (the earliest session of each), with
/// their figures, and each compared with the one before it of at least [`MIN_HOURS`]: on the
/// GPUs and kinds of session both were played on, each weighted by the newer commit's hours.
pub fn by_commit(rows: &[DailyRow], first_seen: &HashMap<String, i64>) -> Vec<CommitFigures> {
    let mut commits: BTreeMap<&str, Vec<&DailyRow>> = BTreeMap::new();
    for row in rows {
        commits.entry(&row.build_commit).or_default().push(row);
    }
    let mut order: Vec<(&str, Vec<&DailyRow>)> = commits.into_iter().collect();
    order.sort_by_key(|(commit, rows)| {
        (
            first_seen.get(*commit).copied().unwrap_or(i64::MAX),
            rows.iter().map(|row| row.day).min(),
        )
    });
    let mut out: Vec<CommitFigures> = Vec::new();
    let mut previous: Option<(&str, &Vec<&DailyRow>)> = None;
    for (commit, rows) in &order {
        let figures = figures(rows.iter().copied());
        let regression = previous.and_then(|(before_commit, before_rows)| {
            let (before, after) = matched(rows, before_rows)?;
            let changes = changes(&before, &after);
            (!changes.is_empty()).then(|| Regression {
                against: before_commit.to_owned(),
                changes,
            })
        });
        let days = rows.iter().map(|row| row.day);
        out.push(CommitFigures {
            commit: commit.to_string(),
            first_day: days
                .clone()
                .min()
                .map(|d| d.to_string())
                .unwrap_or_default(),
            last_day: days.max().map(|d| d.to_string()).unwrap_or_default(),
            figures: figures.clone(),
            regression,
        });
        if figures.hours >= MIN_HOURS {
            previous = Some((commit, rows));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::{Date, Month};

    fn row(day: u8, commit: &str, gpu: &str, hours: f32, p95: f32, hitches: f32) -> DailyRow {
        DailyRow {
            day: Date::from_calendar_date(2026, Month::December, day).unwrap(),
            build_commit: commit.into(),
            gpu: gpu.into(),
            kind: "solo".into(),
            hours,
            sessions: 1,
            players: 1,
            frame_p50: 10.,
            frame_p95: p95,
            under30_share: 0.,
            hitches_per_min: hitches,
        }
    }

    #[test]
    fn a_commit_worse_on_the_same_gpus_is_a_regression() {
        let rows = [
            row(1, "old", "rtx", 2., 14., 0.2),
            row(1, "old", "igpu", 2., 40., 0.2),
            row(2, "new", "rtx", 2., 14., 0.6),
        ];
        let first = HashMap::from([("old".into(), 1), ("new".into(), 2)]);
        let commits = by_commit(&rows, &first);
        assert_eq!(commits[0].commit, "old");
        assert!(commits[0].regression.is_none());
        let regression = commits[1].regression.as_ref().unwrap();
        assert_eq!(regression.against, "old");
        // the frame is the same on the GPU both had: the integrated one does not count
        assert_eq!(
            regression
                .changes
                .iter()
                .map(|c| c.metric)
                .collect::<Vec<_>>(),
            ["hitches_per_min"]
        );
    }

    #[test]
    fn small_moves_and_short_play_are_no_regression() {
        let rows = [
            row(1, "old", "rtx", 2., 14., 0.2),
            row(2, "new", "rtx", 2., 15., 0.21),
            row(3, "newer", "rtx", 0.1, 40., 3.),
        ];
        let first = HashMap::from([("old".into(), 1), ("new".into(), 2), ("newer".into(), 3)]);
        let commits = by_commit(&rows, &first);
        assert!(commits.iter().all(|c| c.regression.is_none()));
    }
}
