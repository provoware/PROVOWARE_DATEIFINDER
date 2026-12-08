//! Best-effort bounded descendant snapshot. No scan of unrelated /proc PIDs.
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    time::{Duration, Instant},
};

use super::{bounded_read, field};

const MAX_PROCESSES: usize = 64;
const MAX_THREADS: usize = 256;
const BUDGET: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Identity {
    pid: u32,
    start_ticks: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stat {
    identity: Identity,
    parent: u32,
    cpu_ticks: u64,
}

#[derive(Clone, Copy, Debug)]
struct Counters {
    cpu_ticks: u64,
    rss: Option<u64>,
    swap: Option<u64>,
    read: Option<u64>,
    write: Option<u64>,
}

#[derive(Debug)]
pub(super) struct Snapshot(BTreeMap<Identity, Counters>);

pub(super) struct Totals {
    pub count: usize,
    pub rss: Option<u64>,
    pub swap: Option<u64>,
    pub cpu: Option<f64>,
    pub read: Option<u64>,
    pub write: Option<u64>,
}

fn parse_stat(pid: u32, text: &str) -> Option<Stat> {
    // comm can contain spaces and closing parentheses; fields after its last
    // closing parenthesis are numeric except for the single state character.
    let (prefix, rest) = text.rsplit_once(") ")?;
    let (number, _) = prefix.split_once(" (")?;
    if number.parse::<u32>().ok()? != pid {
        return None;
    }
    let parts: Vec<_> = rest.split_whitespace().collect();
    let parent = parts.get(1)?.parse().ok()?;
    let user = parts.get(11)?.parse::<u64>().ok()?;
    let system = parts.get(12)?.parse::<u64>().ok()?;
    let start_ticks = parts.get(19)?.parse().ok()?;
    Some(Stat {
        identity: Identity { pid, start_ticks },
        parent,
        cpu_ticks: user.checked_add(system)?,
    })
}

fn stat(pid: u32) -> Option<Stat> {
    parse_stat(pid, &bounded_read(&format!("/proc/{pid}/stat"))?)
}

fn children(pid: u32, started: Instant, threads: &mut usize) -> Option<BTreeSet<u32>> {
    let mut result = BTreeSet::new();
    for task in fs::read_dir(format!("/proc/{pid}/task")).ok()? {
        *threads += 1;
        if *threads > MAX_THREADS || started.elapsed() > BUDGET {
            return None;
        }
        let tid = task.ok()?.file_name().to_str()?.parse::<u32>().ok()?;
        let text = bounded_read(&format!("/proc/{pid}/task/{tid}/children"))?;
        for child in text.split_whitespace() {
            let child = child.parse::<u32>().ok()?;
            if child == 0 || child == pid {
                return None;
            }
            result.insert(child);
            if result.len() > MAX_PROCESSES {
                return None;
            }
        }
    }
    Some(result)
}

pub(super) fn collect() -> Option<Snapshot> {
    let started = Instant::now();
    let root = std::process::id();
    let mut queue = VecDeque::from([(root, None)]);
    let mut seen = BTreeSet::new();
    let mut values = BTreeMap::new();
    let mut parents = BTreeMap::new();
    let mut threads = 0;
    while let Some((pid, expected_parent)) = queue.pop_front() {
        if started.elapsed() > BUDGET || seen.len() >= MAX_PROCESSES || !seen.insert(pid) {
            return None;
        }
        let before = stat(pid)?;
        if expected_parent.is_some_and(|parent| before.parent != parent) {
            return None;
        }
        let status = bounded_read(&format!("/proc/{pid}/status"))?;
        let io = bounded_read(&format!("/proc/{pid}/io"));
        let descendants = children(pid, started, &mut threads)?;
        let after = stat(pid)?;
        if before.identity != after.identity || before.parent != after.parent {
            return None;
        }
        parents.insert(before.identity, before.parent);
        values.insert(
            before.identity,
            Counters {
                cpu_ticks: after.cpu_ticks,
                rss: field(&status, "VmRSS:", true),
                swap: field(&status, "VmSwap:", true),
                read: io
                    .as_deref()
                    .and_then(|text| field(text, "read_bytes:", false)),
                write: io
                    .as_deref()
                    .and_then(|text| field(text, "write_bytes:", false)),
            },
        );
        for child in descendants {
            if queue.len() + seen.len() >= MAX_PROCESSES {
                return None;
            }
            queue.push_back((child, Some(pid)));
        }
    }
    // Reject a PID reuse or reparenting detected before returning the snapshot.
    for identity in values.keys() {
        let current = stat(identity.pid)?;
        if started.elapsed() > BUDGET
            || current.identity != *identity
            || parents.get(identity).copied() != Some(current.parent)
        {
            return None;
        }
    }
    Some(Snapshot(values))
}

fn sum(values: &BTreeMap<Identity, Counters>, metric: fn(&Counters) -> Option<u64>) -> Option<u64> {
    values
        .values()
        .try_fold(0_u64, |total, value| total.checked_add(metric(value)?))
}

fn delta(
    current: &Snapshot,
    previous: &Snapshot,
    metric: fn(&Counters) -> Option<u64>,
) -> Option<u64> {
    if !current.0.keys().eq(previous.0.keys()) {
        return None;
    }
    current.0.iter().try_fold(0_u64, |total, (key, value)| {
        let difference = metric(value)?.checked_sub(metric(previous.0.get(key)?)?)?;
        total.checked_add(difference)
    })
}

impl Snapshot {
    pub(super) fn totals(&self, previous: Option<&Self>, elapsed: f64) -> Totals {
        // SAFETY: sysconf accepts this constant and has no pointer arguments.
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let rates_valid = elapsed.is_finite() && elapsed > 0.0 && elapsed <= 10.0;
        let rate = |metric: fn(&Counters) -> Option<u64>| {
            if !rates_valid {
                return None;
            }
            let value = delta(self, previous?, metric)? as f64 / elapsed;
            (value.is_finite() && value < u64::MAX as f64).then_some(value.round() as u64)
        };
        let cpu = if rates_valid && hz > 0 {
            previous
                .and_then(|old| delta(self, old, |value| Some(value.cpu_ticks)))
                .map(|ticks| 100.0 * ticks as f64 / hz as f64 / elapsed)
        } else {
            None
        };
        Totals {
            count: self.0.len(),
            rss: sum(&self.0, |value| value.rss),
            swap: sum(&self.0, |value| value.swap),
            cpu,
            read: rate(|value| value.read),
            write: rate(|value| value.write),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_parses_parent_start_and_cpu_even_with_parentheses_in_name() {
        let mut fields = vec!["0"; 20];
        fields[0] = "S";
        fields[1] = "7";
        fields[11] = "13";
        fields[12] = "17";
        fields[19] = "99";
        let text = format!("42 (name ) with spaces) {}", fields.join(" "));
        let value = parse_stat(42, &text).unwrap();
        assert_eq!(value.parent, 7);
        assert_eq!(value.identity.start_ticks, 99);
        assert_eq!(value.cpu_ticks, 30);
        assert!(parse_stat(43, &text).is_none());
    }

    #[test]
    fn missing_metrics_and_changed_identity_never_become_zero_rates() {
        let id = Identity {
            pid: 7,
            start_ticks: 2,
        };
        let counters = Counters {
            cpu_ticks: 10,
            rss: Some(50),
            swap: None,
            read: Some(100),
            write: Some(0),
        };
        let old = Snapshot(BTreeMap::from([(id, counters)]));
        let current = Snapshot(BTreeMap::from([(
            id,
            Counters {
                read: Some(300),
                ..counters
            },
        )]));
        let totals = current.totals(Some(&old), 2.0);
        assert_eq!(totals.count, 1);
        assert_eq!(totals.rss, Some(50));
        assert_eq!(totals.swap, None);
        assert_eq!(totals.read, Some(100));
        assert_eq!(totals.write, Some(0));
        let reused = Snapshot(BTreeMap::from([(
            Identity {
                pid: 7,
                start_ticks: 3,
            },
            counters,
        )]));
        assert_eq!(reused.totals(Some(&old), 2.0).read, None);
        assert_eq!(current.totals(Some(&old), 60.0).read, None);
    }
}
