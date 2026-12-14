//! Host resource detection and live-analysis limits.
use crate::review::{session::Resources, types::LiveSettings};
use std::collections::{BTreeMap, BTreeSet};

/// Limits live analysis to this machine's share of threads and a bounded
/// hash size, so concurrent engine slots never oversubscribe the host.
pub fn clamp_live_settings(mut settings: LiveSettings, slots: usize) -> LiveSettings {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    settings.threads = settings.threads.min((threads / slots.max(1)).max(1) as u32);
    settings.memory_mb = settings.memory_mb.min(512);
    settings
}

/// Fallback memory budget in MiB when host total RAM cannot be read.
const FALLBACK_MEMORY_MB: u32 = 2048;
/// Minimum host memory budget in MiB reported to session sizing.
const MIN_MEMORY_MB: u32 = 16;
/// Maximum thread count reported to session sizing.
const MAX_DETECTED_THREADS: u32 = 256;

pub fn detect_resources() -> Option<Resources> {
    let threads = read_proc_file("/proc/cpuinfo")
        .as_deref()
        .and_then(parse_cpuinfo_physical_cores)
        .or_else(|| {
            std::thread::available_parallelism()
                .ok()
                .map(|n| u32::try_from((n.get() / 2).max(1)).unwrap_or(MAX_DETECTED_THREADS))
        })?
        .clamp(1, MAX_DETECTED_THREADS);
    let memory_mb = read_proc_file("/proc/meminfo")
        .as_deref()
        .and_then(parse_meminfo_mb)
        .unwrap_or(FALLBACK_MEMORY_MB)
        .clamp(MIN_MEMORY_MB, u32::MAX);
    Some(Resources { threads, memory_mb })
}

pub fn parse_cpuinfo_physical_cores(cpuinfo: &str) -> Option<u32> {
    #[derive(Default)]
    struct CpuBlock {
        seen_processor: bool,
        physical_id: Option<u32>,
        core_id: Option<u32>,
        cpu_cores: Option<u32>,
    }

    impl CpuBlock {
        fn is_empty(&self) -> bool {
            !self.seen_processor
                && self.physical_id.is_none()
                && self.core_id.is_none()
                && self.cpu_cores.is_none()
        }
    }

    let mut unique_cores = BTreeSet::new();
    let mut sockets_with_core_id = BTreeSet::new();
    let mut socket_cpu_cores = BTreeMap::new();
    let mut block = CpuBlock::default();

    let mut flush = |block: &mut CpuBlock| {
        let pid = block.physical_id.unwrap_or(0);
        if let Some(cid) = block.core_id {
            unique_cores.insert((pid, cid));
            sockets_with_core_id.insert(pid);
        } else if let Some(cores) = block.cpu_cores.filter(|&c| c > 0) {
            socket_cpu_cores
                .entry(pid)
                .and_modify(|existing: &mut u32| *existing = (*existing).max(cores))
                .or_insert(cores);
        }
        *block = CpuBlock::default();
    };

    for line in cpuinfo.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut block);
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "processor" => {
                if !block.is_empty() {
                    flush(&mut block);
                }
                block.seen_processor = true;
            }
            "physical id" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    block.physical_id = Some(parsed);
                }
            }
            "core id" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    block.core_id = Some(parsed);
                }
            }
            "cpu cores" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    block.cpu_cores = Some(parsed);
                }
            }
            _ => {}
        }
    }
    flush(&mut block);

    let mut total = u32::try_from(unique_cores.len()).unwrap_or(u32::MAX);
    for (pid, cores) in socket_cpu_cores {
        if !sockets_with_core_id.contains(&pid) {
            total = total.saturating_add(cores);
        }
    }
    (total > 0).then_some(total)
}

pub fn parse_meminfo_mb(meminfo: &str) -> Option<u32> {
    for line in meminfo.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("MemTotal:") {
            let mut parts = rest.split_whitespace();
            let kb = parts.next()?.parse::<u64>().ok()?;
            if let Some(unit) = parts.next()
                && !unit.eq_ignore_ascii_case("kb")
            {
                return None;
            }
            let mb = u32::try_from(kb / 1024).unwrap_or(u32::MAX);
            return Some(mb);
        }
    }
    None
}

pub fn read_proc_file(path: &str) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string(path).ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        None
    }
}

/// Resolves Stockfish without making a missing executable fatal for the bridge.
// Two bounded groups allow analysis and play to progress together without
// creating a process for every open tab. Each owner awaits its own teardown.
pub fn engine_slots() -> usize {
    std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpuinfo_physical_cores_deduplicates_smt_and_handles_socket_fallbacks() {
        let smt_dual_socket = "\
processor\t: 0
physical id\t: 0
core id\t\t: 0
cpu cores\t: 2

processor\t: 1
physical id\t: 0
core id\t\t: 4
cpu cores\t: 2

processor\t: 2
physical id\t: 0
core id\t\t: 0
cpu cores\t: 2

processor\t: 3
physical id\t: 0
core id\t\t: 4
cpu cores\t: 2

processor\t: 4
physical id\t: 1
core id\t\t: 0
cpu cores\t: 2

processor\t: 5
physical id\t: 1
core id\t\t: 8
cpu cores\t: 2
";
        assert_eq!(parse_cpuinfo_physical_cores(smt_dual_socket), Some(4));

        let without_core_id = "\
processor\t: 0
physical id\t: 0
cpu cores\t: 4

processor\t: 1
physical id\t: 0
cpu cores\t: 4

processor\t: 2
physical id\t: 1
cpu cores\t: 2
";
        assert_eq!(parse_cpuinfo_physical_cores(without_core_id), Some(6));

        let single_socket_cpu_cores_only = "\
processor\t: 0
cpu cores\t: 6

processor\t: 1
cpu cores\t: 6
";
        assert_eq!(
            parse_cpuinfo_physical_cores(single_socket_cpu_cores_only),
            Some(6)
        );

        let hybrid_sockets = "\
processor\t: 0
physical id\t: 0
core id\t\t: 0

processor\t: 1
physical id\t: 0
core id\t\t: 1

processor\t: 2
physical id\t: 1
cpu cores\t: 4
";
        assert_eq!(parse_cpuinfo_physical_cores(hybrid_sockets), Some(6));

        let no_topology = "\
processor\t: 0
BogoMIPS\t: 108.00

processor\t: 1
BogoMIPS\t: 108.00
";
        assert_eq!(parse_cpuinfo_physical_cores(no_topology), None);
        assert_eq!(parse_cpuinfo_physical_cores(""), None);
    }

    #[test]
    fn meminfo_mb_converts_kilobytes_and_saturates_overflow() {
        let meminfo = "\
MemFree:          512000 kB
MemTotal:       16777216 kB
MemAvailable:   12000000 kB
";
        assert_eq!(parse_meminfo_mb(meminfo), Some(16384));
        assert_eq!(parse_meminfo_mb("MemTotal: 2097152\n"), Some(2048));
        assert_eq!(parse_meminfo_mb("MemTotal: 8192 kB\n"), Some(8));
        assert_eq!(
            parse_meminfo_mb(&format!("MemTotal: {} kB\n", u64::MAX)),
            Some(u32::MAX)
        );
        assert_eq!(parse_meminfo_mb(""), None);
        assert_eq!(parse_meminfo_mb("MemFree: 1024 kB\n"), None);
        assert_eq!(parse_meminfo_mb("MemTotal: invalid kB\n"), None);
        assert_eq!(parse_meminfo_mb("MemTotal: 16 MB\n"), None);
    }

    #[test]
    fn detect_resources_returns_bounded_threads_and_memory() {
        let resources = detect_resources().expect("host resources should be detected");
        assert!(
            (1..=256).contains(&resources.threads),
            "threads out of bounds: {}",
            resources.threads
        );
        assert!(
            resources.memory_mb >= 16,
            "memory_mb below minimum: {}",
            resources.memory_mb
        );
    }
}
