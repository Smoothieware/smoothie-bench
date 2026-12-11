//! Memory and processor use of the product's processes, read from `/proc`.
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

/// The kernel's fixed unit of the times in `/proc/<pid>/stat`.
const TICKS_PER_SECOND: f64 = 100.0;

#[derive(Debug, Clone, Copy)]
struct Sample {
    ticks: u64,
    at: Instant,
    cpu_percent: f32,
}

/// Remembers the last sample of each process.
#[derive(Debug, Default)]
pub struct ProcessSampler(Mutex<BTreeMap<u32, Sample>>);

/// Processor time used, from the text of `/proc/<pid>/stat` (the name may hold spaces and brackets).
fn ticks_of(stat: &str) -> Option<u64> {
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
    let user: u64 = fields.next()?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    Some(user + system)
}

/// Resident bytes, from the text of `/proc/<pid>/status`.
fn resident_of(status: &str) -> Option<u64> {
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
    line.split_whitespace().next()?.parse::<u64>().ok().map(|kib| kib * 1024)
}

impl ProcessSampler {
    /// Takes a new processor sample of each pid and forgets the others.
    pub fn sample(&self, pids: &[u32]) {
        let mut samples = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        samples.retain(|pid, _| pids.contains(pid));
        for pid in pids {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok();
            let Some(ticks) = stat.as_deref().and_then(ticks_of) else { continue };
            let at = Instant::now();
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let cpu_percent = samples.get(pid).map_or(0.0, |last| {
                let seconds = at.duration_since(last.at).as_secs_f64().max(0.001);
                (ticks.saturating_sub(last.ticks) as f64 / TICKS_PER_SECOND / seconds * 100.0) as f32
            });
            samples.insert(*pid, Sample { ticks, at, cpu_percent });
        }
    }

    /// Resident bytes now and the processor use of the last sample.
    #[must_use]
    pub fn usage(&self, pid: u32) -> (u64, f32) {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok();
        let cpu = self.0.lock().ok().and_then(|samples| samples.get(&pid).map(|s| s.cpu_percent));
        (status.as_deref().and_then(resident_of).unwrap_or(0), cpu.unwrap_or(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_proc_texts() {
        let stat = "7 (a ) b) S 1 7 7 0 -1 0 0 0 0 0 250 50 0 0 20 0";
        assert_eq!(ticks_of(stat), Some(300));
        assert_eq!(resident_of("Name:\tx\nVmRSS:\t  12 kB\n"), Some(12 * 1024));
    }

    #[test]
    fn samples_this_process() {
        let sampler = ProcessSampler::default();
        let own = std::process::id();
        sampler.sample(&[own]);
        assert!(sampler.usage(own).0 > 0);
    }
}
