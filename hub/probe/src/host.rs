//! The machine: its disk (the partition of Docker's data), its memory, its load, its uptime and
//! the bytes of its network interfaces, read from `statvfs` and `/proc`.

use std::{ffi::CString, io, os::unix::ffi::OsStrExt, path::Path};

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Host {
    pub hostname: String,
    pub uptime_seconds: u64,
    /// The load averages over 1, 5 and 15 minutes.
    pub load: [f64; 3],
    pub cpus: usize,
    pub memory: Option<Memory>,
    pub disk: Option<Disk>,
    /// The bytes of every interface but loopback since the machine started.
    pub network: Option<Network>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Network {
    pub received: u64,
    pub sent: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Memory {
    pub total: u64,
    /// What can be had without swapping (`MemAvailable`).
    pub available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Disk {
    /// The folder measured.
    pub path: String,
    pub total: u64,
    /// What an unprivileged process may still write.
    pub available: u64,
}

/// Reads the machine; a part it cannot read is left out.
pub fn read(disk: &Path) -> Host {
    let proc = |file: &str| std::fs::read_to_string(Path::new("/proc").join(file));
    Host {
        hostname: proc("sys/kernel/hostname")
            .map(|name| name.trim().to_owned())
            .unwrap_or_default(),
        uptime_seconds: proc("uptime")
            .ok()
            .and_then(|uptime| uptime.split('.').next()?.parse().ok())
            .unwrap_or(0),
        load: proc("loadavg")
            .map(|load| load_of(&load))
            .unwrap_or_default(),
        cpus: std::thread::available_parallelism().map_or(1, |n| n.get()),
        memory: proc("meminfo").ok().and_then(|info| memory_of(&info)),
        disk: disk_of(disk)
            .inspect_err(
                |error| tracing::warn!(%error, path = %disk.display(), "cannot measure the disk"),
            )
            .ok(),
        network: proc("net/dev").ok().and_then(|dev| network_of(&dev)),
    }
}

/// The bytes received and sent of `/proc/net/dev`, every interface but `lo` together.
fn network_of(dev: &str) -> Option<Network> {
    let mut network = Network {
        received: 0,
        sent: 0,
    };
    let mut any = false;
    // two lines of headers, then `name: rx_bytes rx_packets … (8 fields) tx_bytes …`
    for line in dev.lines().skip(2) {
        let Some((name, fields)) = line.split_once(':') else {
            continue;
        };
        if name.trim() == "lo" {
            continue;
        }
        let fields: Vec<u64> = fields
            .split_whitespace()
            .filter_map(|field| field.parse().ok())
            .collect();
        if let (Some(received), Some(sent)) = (fields.first(), fields.get(8)) {
            network.received += received;
            network.sent += sent;
            any = true;
        }
    }
    any.then_some(network)
}

fn load_of(loadavg: &str) -> [f64; 3] {
    let mut load = [0.0; 3];
    for (slot, value) in load.iter_mut().zip(loadavg.split_whitespace()) {
        *slot = value.parse().unwrap_or(0.0);
    }
    load
}

/// `MemTotal` and the others of `/proc/meminfo`, in bytes (it writes kB).
fn memory_of(meminfo: &str) -> Option<Memory> {
    let field = |name: &str| {
        meminfo.lines().find_map(|line| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            Some(rest.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
        })
    };
    Some(Memory {
        total: field("MemTotal")?,
        available: field("MemAvailable")?,
        swap_total: field("SwapTotal").unwrap_or(0),
        swap_free: field("SwapFree").unwrap_or(0),
    })
}

// the fields' types differ from one platform to the next: u64 on Linux x86_64, not everywhere
#[allow(clippy::unnecessary_cast)]
fn disk_of(path: &Path) -> io::Result<Disk> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a NUL in the path"))?;
    // SAFETY: `c_path` is a valid C string that lives across the call, and `stats` is a
    // zeroed `statvfs` that the call fills.
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::statvfs(c_path.as_ptr(), &mut stats) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    let block = stats.f_frsize as u64;
    Ok(Disk {
        path: path.display().to_string(),
        total: stats.f_blocks as u64 * block,
        available: stats.f_bavail as u64 * block,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_is_read() {
        assert_eq!(load_of("0.52 1.03 0.98 2/812 4242\n"), [0.52, 1.03, 0.98]);
        let memory = memory_of(
            "MemTotal:        8000000 kB\nMemFree:  100 kB\nMemAvailable:    3000000 kB\nSwapTotal: 0 kB\n",
        )
        .unwrap();
        assert_eq!(memory.total, 8_000_000 * 1024);
        assert_eq!(memory.available, 3_000_000 * 1024);
        assert_eq!(memory.swap_free, 0);
        assert_eq!(memory_of("MemFree: 1 kB"), None);
    }

    #[test]
    fn the_network_is_every_interface_but_loopback() {
        let dev = "Inter-|   Receive                                                |  Transmit\n \
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n \
    lo: 5000 10 0 0 0 0 0 0 5000 10 0 0 0 0 0 0\n \
  eth0: 1200 7 0 0 0 0 0 0 3400 9 0 0 0 0 0 0\n \
docker0: 100 1 0 0 0 0 0 0 200 2 0 0 0 0 0 0\n";
        assert_eq!(
            network_of(dev),
            Some(Network {
                received: 1300,
                sent: 3600
            })
        );
        assert_eq!(network_of("header\nheader\n"), None);
    }

    #[test]
    fn the_disk_of_a_folder_is_measured() {
        let disk = disk_of(Path::new("/")).unwrap();
        assert!(disk.total > 0 && disk.available <= disk.total);
        assert!(disk_of(Path::new("/no/such/folder")).is_err());
    }
}
