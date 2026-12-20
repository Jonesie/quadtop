//! Reads the kernel's counters from /proc and /sys and turns them into rates.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;
use std::{fs, io};

/// Bytes moved since boot by one disk or network interface: (in, out).
type Counters = HashMap<String, (u64, u64)>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuTimes {
    pub busy: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Memory {
    pub total: u64,
    pub used: u64,
    pub swap_total: u64,
    pub swap_used: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Filesystem {
    pub mount: String,
    pub used_percent: f64,
}

/// Everything the screen shows for one moment in time. Rates are bytes per second.
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub cpu_percent: f64,
    pub cores: usize,
    pub load: String,
    pub memory: Memory,
    pub disk_read: f64,
    pub disk_write: f64,
    pub filesystems: Vec<Filesystem>,
    pub net_down: f64,
    pub net_up: f64,
    pub interfaces: Vec<String>,
}

struct Raw {
    at: Instant,
    cpu: CpuTimes,
    disks: Counters,
    nets: Counters,
}

pub struct Sampler {
    previous: Raw,
}

impl Sampler {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            previous: read_raw()?.0,
        })
    }

    /// Takes a new reading and compares it with the last one.
    pub fn sample(&mut self) -> io::Result<Sample> {
        let (now, cores) = read_raw()?;
        let before = &self.previous;
        let seconds = now.at.duration_since(before.at).as_secs_f64();
        let (disk_read, disk_write) = rates(&before.disks, &now.disks, seconds);
        let (net_down, net_up) = rates(&before.nets, &now.nets, seconds);
        let mut interfaces: Vec<String> = now.nets.keys().cloned().collect();
        interfaces.sort();
        let load = read("/proc/loadavg")?;
        let sample = Sample {
            cpu_percent: cpu_percent(before.cpu, now.cpu),
            cores,
            load: load.split(' ').next().unwrap_or_default().to_string(),
            memory: parse_meminfo(&read("/proc/meminfo")?),
            disk_read,
            disk_write,
            filesystems: filesystems(&read("/proc/mounts")?),
            net_down,
            net_up,
            interfaces,
        };
        self.previous = now;
        Ok(sample)
    }
}

/// Like `fs::read_to_string`, but the error names the file.
fn read(path: &str) -> io::Result<String> {
    fs::read_to_string(path).map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))
}

fn read_raw() -> io::Result<(Raw, usize)> {
    let stat = read("/proc/stat")?;
    let (cpu, cores) = parse_stat(&stat);
    let mut disks = parse_diskstats(&read("/proc/diskstats")?);
    // Only whole, real disks have this link: not partitions, loop devices, zram or RAID layers,
    // which would count the same bytes twice.
    disks.retain(|name, _| Path::new("/sys/block").join(name).join("device").exists());
    let nets = real_interfaces(parse_net_dev(&read("/proc/net/dev")?), |name| {
        Path::new("/sys/class/net")
            .join(name)
            .join("device")
            .exists()
    });
    let at = Instant::now();
    Ok((
        Raw {
            at,
            cpu,
            disks,
            nets,
        },
        cores,
    ))
}

/// Total CPU times and the number of cores.
fn parse_stat(text: &str) -> (CpuTimes, usize) {
    let mut times = CpuTimes::default();
    let mut cores = 0;
    for line in text.lines().take_while(|l| l.starts_with("cpu")) {
        let mut fields = line.split_whitespace();
        if fields.next() != Some("cpu") {
            cores += 1;
            continue;
        }
        // user nice system idle iowait irq softirq steal; the guest times after these are
        // already included in user and nice.
        let values: Vec<u64> = fields.take(8).filter_map(|f| f.parse().ok()).collect();
        let idle: u64 = values.iter().skip(3).take(2).sum();
        times.total = values.iter().sum();
        times.busy = times.total - idle;
    }
    (times, cores)
}

fn cpu_percent(before: CpuTimes, now: CpuTimes) -> f64 {
    let total = now.total.saturating_sub(before.total);
    let busy = now.busy.saturating_sub(before.busy);
    if total == 0 {
        return 0.0;
    }
    (100.0 * busy as f64 / total as f64).min(100.0)
}

fn parse_meminfo(text: &str) -> Memory {
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0)
            * 1024
    };
    let total = field("MemTotal");
    let swap_total = field("SwapTotal");
    Memory {
        total,
        used: total.saturating_sub(field("MemAvailable")),
        swap_total,
        swap_used: swap_total.saturating_sub(field("SwapFree")),
    }
}

fn parse_diskstats(text: &str) -> Counters {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            // The kernel always counts 512-byte sectors here, whatever the disk uses.
            let bytes = |i: usize| Some(f.get(i)?.parse::<u64>().ok()? * 512);
            Some((f.get(2)?.to_string(), (bytes(5)?, bytes(9)?)))
        })
        .collect()
}

fn parse_net_dev(text: &str) -> Counters {
    text.lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once(':')?;
            let f: Vec<&str> = rest.split_whitespace().collect();
            Some((
                name.trim().to_string(),
                (f.first()?.parse().ok()?, f.get(8)?.parse().ok()?),
            ))
        })
        .collect()
}

/// Keeps hardware interfaces, so Docker bridges and VPNs don't count traffic twice. Where there
/// are none (inside a container, say), keeps everything except loopback.
fn real_interfaces(mut all: Counters, is_hardware: impl Fn(&str) -> bool) -> Counters {
    let any_hardware = all.keys().any(|name| is_hardware(name));
    all.retain(|name, _| {
        if any_hardware {
            is_hardware(name)
        } else {
            name != "lo"
        }
    });
    all
}

/// Bytes per second over all devices. A device that has just appeared, or whose counter went
/// backwards, adds nothing.
fn rates(before: &Counters, now: &Counters, seconds: f64) -> (f64, f64) {
    if seconds <= 0.0 {
        return (0.0, 0.0);
    }
    let (mut inward, mut outward) = (0, 0);
    for (name, new) in now {
        if let Some(old) = before.get(name) {
            inward += new.0.saturating_sub(old.0);
            outward += new.1.saturating_sub(old.1);
        }
    }
    (inward as f64 / seconds, outward as f64 / seconds)
}

/// Mount points of local disks, one per device (bind mounts repeat the device).
fn parse_mounts(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    let mut mounts = Vec::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let (Some(device), Some(mount)) = (fields.next(), fields.next()) else {
            continue;
        };
        if !device.starts_with("/dev/") || device.starts_with("/dev/loop") || seen.contains(&device)
        {
            continue;
        }
        seen.push(device);
        mounts.push(mount.replace("\\040", " "));
    }
    mounts
}

fn filesystems(mounts: &str) -> Vec<Filesystem> {
    parse_mounts(mounts)
        .into_iter()
        .filter_map(|mount| {
            let s = rustix::fs::statvfs(mount.as_str()).ok()?;
            let used = s.f_blocks.saturating_sub(s.f_bfree);
            // Same sum as df: space reserved for root is neither used nor available.
            let usable = used + s.f_bavail;
            (usable > 0).then(|| Filesystem {
                used_percent: 100.0 * used as f64 / usable as f64,
                mount,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counters(items: &[(&str, u64, u64)]) -> Counters {
        items
            .iter()
            .map(|(n, a, b)| (n.to_string(), (*a, *b)))
            .collect()
    }

    #[test]
    fn stat_counts_iowait_as_idle_and_ignores_guest() {
        let text = "cpu  10 1 5 70 10 2 1 1 9 9\ncpu0 5 0 0 0 0 0 0 0 0 0\ncpu1 5 0 0 0 0 0 0 0 0 0\nintr 1 2\n";
        let (times, cores) = parse_stat(text);
        assert_eq!(
            times,
            CpuTimes {
                busy: 20,
                total: 100
            }
        );
        assert_eq!(cores, 2);
    }

    #[test]
    fn cpu_percent_uses_the_change_between_readings() {
        let before = CpuTimes {
            busy: 100,
            total: 1000,
        };
        let now = CpuTimes {
            busy: 150,
            total: 1200,
        };
        assert_eq!(cpu_percent(before, now), 25.0);
        assert_eq!(cpu_percent(now, now), 0.0);
    }

    #[test]
    fn memory_used_excludes_what_the_kernel_can_reclaim() {
        let text = "MemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 750 kB\nSwapTotal: 200 kB\nSwapFree: 150 kB\n";
        assert_eq!(
            parse_meminfo(text),
            Memory {
                total: 1000 * 1024,
                used: 250 * 1024,
                swap_total: 200 * 1024,
                swap_used: 50 * 1024,
            }
        );
    }

    #[test]
    fn diskstats_converts_sectors_to_bytes() {
        let text = "   8  16 sdb 147600 33802 10 39281 6366813 2174739 20 11315755 0 1 2\n";
        assert_eq!(parse_diskstats(text), counters(&[("sdb", 5120, 10240)]));
    }

    #[test]
    fn net_dev_skips_headers_and_handles_missing_space() {
        let text = "Inter-|   Receive  |  Transmit\n face |bytes packets|bytes\n    lo: 5 1 0 0 0 0 0 0 5 1 0 0 0 0 0 0\nenp14s0:25 4 0 0 0 0 0 0 96 1 0 0 0 0 0 0\n";
        assert_eq!(
            parse_net_dev(text),
            counters(&[("lo", 5, 5), ("enp14s0", 25, 96)])
        );
    }

    #[test]
    fn virtual_interfaces_are_left_out_when_there_is_hardware() {
        let all = counters(&[("lo", 1, 1), ("docker0", 1, 1), ("enp14s0", 1, 1)]);
        let kept = real_interfaces(all, |n| n == "enp14s0");
        assert_eq!(kept, counters(&[("enp14s0", 1, 1)]));
    }

    #[test]
    fn without_hardware_everything_but_loopback_counts() {
        let kept = real_interfaces(counters(&[("lo", 1, 1), ("eth0", 1, 1)]), |_| false);
        assert_eq!(kept, counters(&[("eth0", 1, 1)]));
    }

    #[test]
    fn rates_survive_new_devices_and_counter_resets() {
        let before = counters(&[("a", 100, 100), ("b", 500, 0)]);
        let now = counters(&[("a", 300, 200), ("b", 10, 0), ("new", 9999, 9999)]);
        assert_eq!(rates(&before, &now, 2.0), (100.0, 50.0));
        assert_eq!(rates(&before, &now, 0.0), (0.0, 0.0));
    }

    #[test]
    fn mounts_lists_each_disk_once() {
        let text = "/dev/sdb2 / ext4 rw 0 0\nproc /proc proc rw 0 0\n/dev/sdb2 /nix/store ext4 ro 0 0\n/dev/loop3 /snap/x squashfs ro 0 0\n/dev/sda1 /srv/my\\040data btrfs rw 0 0\n";
        assert_eq!(parse_mounts(text), ["/", "/srv/my data"]);
    }
}
