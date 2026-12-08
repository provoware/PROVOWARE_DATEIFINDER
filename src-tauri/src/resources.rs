//! Bounded Linux process-only sampling. No subprocesses, no file-path IPC.
use serde::Serialize;
#[path = "resource_tree.rs"]
mod resource_tree;
use std::{
    fs::File,
    io::Read,
    sync::Mutex,
    time::{Duration, Instant},
};

const MIN_INTERVAL: Duration = Duration::from_secs(1);
const MAX_PROC_BYTES: u64 = 65536;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResourceSample {
    cpu_percent: Option<f64>,
    ram_bytes: Option<u64>,
    swap_bytes: Option<u64>,
    read_bytes_per_second: Option<u64>,
    write_bytes_per_second: Option<u64>,
    process_count: Option<usize>,
    tree_cpu_percent: Option<f64>,
    tree_rss_bytes: Option<u64>,
    tree_swap_bytes: Option<u64>,
    tree_read_bytes_per_second: Option<u64>,
    tree_write_bytes_per_second: Option<u64>,
}

#[derive(Default)]
pub(crate) struct ResourceSampler(Mutex<Option<Previous>>);

struct Previous {
    at: Instant,
    cpu_seconds: Option<f64>,
    read_bytes: Option<u64>,
    write_bytes: Option<u64>,
    sample: ResourceSample,
    tree: Option<resource_tree::Snapshot>,
}

fn bounded_read(path: &str) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_PROC_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_PROC_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn field(text: &str, key: &str, kilobytes: bool) -> Option<u64> {
    let mut values = text.lines().filter_map(|line| line.strip_prefix(key));
    let mut parts = values.next()?.split_whitespace();
    let value = parts.next()?.parse::<u64>().ok()?;
    if values.next().is_some() {
        return None;
    }
    if kilobytes {
        if parts.next()? != "kB" || parts.next().is_some() {
            return None;
        }
        value.checked_mul(1024)
    } else {
        parts.next().is_none().then_some(value)
    }
}

fn process_cpu_seconds() -> Option<f64> {
    let mut value = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: value is writable and the kernel clock ID is constant.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut value) };
    if result != 0 || value.tv_sec < 0 || !(0..1_000_000_000).contains(&value.tv_nsec) {
        return None;
    }
    Some(value.tv_sec as f64 + value.tv_nsec as f64 / 1e9)
}

fn rate(current: Option<u64>, previous: Option<u64>, elapsed: f64) -> Option<u64> {
    if !elapsed.is_finite() || elapsed <= 0.0 || elapsed > 10.0 {
        return None;
    }
    let delta = current?.checked_sub(previous?)?;
    let value = delta as f64 / elapsed;
    (value.is_finite() && value < u64::MAX as f64).then_some(value.round() as u64)
}

fn cpu_rate(current: Option<f64>, previous: Option<f64>, elapsed: f64) -> Option<f64> {
    if !elapsed.is_finite() || elapsed <= 0.0 || elapsed > 10.0 {
        return None;
    }
    let delta = current? - previous?;
    let value = 100.0 * delta / elapsed;
    (value.is_finite() && value >= 0.0).then_some(value)
}

impl ResourceSampler {
    pub(crate) fn sample(&self) -> Result<ResourceSample, String> {
        let mut state = self.0.lock().map_err(|_| "Ressourcenmessung blockiert.")?;
        let now = Instant::now();
        if let Some(previous) = state.as_ref() {
            if now.duration_since(previous.at) < MIN_INTERVAL {
                return Ok(previous.sample.clone());
            }
        }
        let status = bounded_read("/proc/self/status");
        let io = bounded_read("/proc/self/io");
        let cpu_seconds = process_cpu_seconds();
        let read_bytes = io
            .as_deref()
            .and_then(|text| field(text, "read_bytes:", false));
        let write_bytes = io
            .as_deref()
            .and_then(|text| field(text, "write_bytes:", false));
        let mut sample = ResourceSample {
            ram_bytes: status
                .as_deref()
                .and_then(|text| field(text, "VmRSS:", true)),
            swap_bytes: status
                .as_deref()
                .and_then(|text| field(text, "VmSwap:", true)),
            ..ResourceSample::default()
        };
        if let Some(previous) = state.as_ref() {
            let elapsed = now.duration_since(previous.at).as_secs_f64();
            sample.cpu_percent = cpu_rate(cpu_seconds, previous.cpu_seconds, elapsed);
            sample.read_bytes_per_second = rate(read_bytes, previous.read_bytes, elapsed);
            sample.write_bytes_per_second = rate(write_bytes, previous.write_bytes, elapsed);
        }
        let tree = resource_tree::collect();
        if let Some(snapshot) = tree.as_ref() {
            let previous = state.as_ref();
            let elapsed = previous
                .map(|value| now.duration_since(value.at).as_secs_f64())
                .unwrap_or_default();
            let totals = snapshot.totals(previous.and_then(|value| value.tree.as_ref()), elapsed);
            sample.process_count = Some(totals.count);
            sample.tree_cpu_percent = totals.cpu;
            sample.tree_rss_bytes = totals.rss;
            sample.tree_swap_bytes = totals.swap;
            sample.tree_read_bytes_per_second = totals.read;
            sample.tree_write_bytes_per_second = totals.write;
        }
        *state = Some(Previous {
            at: now,
            cpu_seconds,
            read_bytes,
            write_bytes,
            sample: sample.clone(),
            tree,
        });
        Ok(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_fields_preserve_zero_and_reject_invalid_values() {
        let status = "VmRSS:\t1024 kB\nVmSwap:\t0 kB\n";
        assert_eq!(field(status, "VmRSS:", true), Some(1024 * 1024));
        assert_eq!(field(status, "VmSwap:", true), Some(0));
        assert_eq!(field(status, "VmSize:", true), None);
        assert_eq!(field("VmRSS: 4 MB", "VmRSS:", true), None);
        assert_eq!(field("VmRSS: 4 kB\nVmRSS: 5 kB", "VmRSS:", true), None);
        assert_eq!(
            field("read_bytes: 4096\n", "read_bytes:", false),
            Some(4096)
        );
        assert_eq!(field("read_bytes: -1", "read_bytes:", false), None);
    }

    #[test]
    fn rates_use_elapsed_time_and_never_report_counter_reset_as_usage() {
        assert_eq!(rate(Some(1000), Some(500), 2.0), Some(250));
        assert_eq!(rate(Some(0), Some(500), 2.0), None);
        assert_eq!(rate(Some(500), Some(500), 1.0), Some(0));
        assert_eq!(rate(Some(500), None, 1.0), None);
        assert_eq!(rate(Some(500), Some(0), 0.0), None);
        assert_eq!(cpu_rate(Some(3.0), Some(0.0), 2.0), Some(150.0));
        assert_eq!(cpu_rate(Some(0.0), Some(1.0), 1.0), None);
    }

    #[test]
    fn first_sample_and_immediate_repeat_have_no_invented_rates() {
        let sampler = ResourceSampler::default();
        let first = sampler.sample().unwrap();
        let second = sampler.sample().unwrap();
        assert_eq!(first.cpu_percent, None);
        assert_eq!(first.read_bytes_per_second, None);
        assert_eq!(second.cpu_percent, None);
        assert_eq!(second.ram_bytes, first.ram_bytes);
    }
}
