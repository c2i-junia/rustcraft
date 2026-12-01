//! What the report says of the machine and the build, read when a report is written.

/// The build: the version, how it was built and the binary run.
pub fn build() -> String {
    let exe = std::env::current_exe().ok();
    // `target/<profile>/client`: release, play (release with fast rebuilds), debug
    // a test binary is in `target/<profile>/deps`
    let dir = exe
        .as_ref()
        .and_then(|exe| exe.parent())
        .map(|dir| match dir.file_name() {
            Some(name) if name == "deps" => dir.parent().unwrap_or(dir),
            _ => dir,
        });
    let profile = dir
        .and_then(|dir| dir.file_name())
        .map(|dir| dir.to_string_lossy().into_owned())
        .filter(|dir| ["debug", "release", "play", "bench"].contains(&dir.as_str()));
    let assertions = if cfg!(debug_assertions) {
        "debug assertions on (slow)"
    } else {
        "optimised"
    };
    format!(
        "{} {}, profile {}, {assertions}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        profile.unwrap_or_else(|| "unknown".into()),
    )
}

/// The system: the OS, the CPU and its threads, the memory.
pub fn system() -> String {
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|release| {
            release
                .lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .map(|name| name.trim_matches('"').to_string())
        })
        .unwrap_or_else(|| std::env::consts::OS.to_string());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|k| format!(" (kernel {})", k.trim()))
        .unwrap_or_default();
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|info| {
            info.lines()
                .find_map(|l| l.strip_prefix("model name"))
                .map(|l| l.trim_start_matches([' ', '\t', ':']).to_string())
        })
        .unwrap_or_else(|| std::env::consts::ARCH.to_string());
    let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
    let memory = proc_kib("/proc/meminfo", "MemTotal:")
        .map(|kib| format!(", {:.1} GiB RAM", kib / 1024. / 1024.))
        .unwrap_or_default();
    format!("{os}{kernel}, {cpu}, {threads} threads{memory}")
}

/// The game's memory, resident and its peak (MiB), on Linux.
pub fn memory_mib() -> (f32, f32) {
    let rss = proc_kib("/proc/self/status", "VmRSS:").unwrap_or(0.);
    let peak = proc_kib("/proc/self/status", "VmHWM:").unwrap_or(0.);
    ((rss / 1024.) as f32, (peak / 1024.) as f32)
}

fn proc_kib(file: &str, field: &str) -> Option<f64> {
    std::fs::read_to_string(file)
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix(field))
        .and_then(|rest| rest.trim().trim_end_matches(" kB").parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_and_the_system_are_told() {
        assert!(build().starts_with("client "), "{}", build());
        assert!(system().contains("threads"), "{}", system());
        if cfg!(target_os = "linux") {
            assert!(memory_mib().0 > 0.);
        }
    }
}
