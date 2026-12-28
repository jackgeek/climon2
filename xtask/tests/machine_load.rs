//! #1563: each Linux gate run records how busy its machine was, so the next step up in
//! the gate's load is chosen from data. `tools/machine-load.py sample` appends samples of
//! /proc to a log, and `summary` prints the load, CPU busy share and memory in use.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn python() -> PathBuf {
    env::var_os("CLIMON2_QUALITY_PYTHON")
        .unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into())
        .into()
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/machine-load.py")
}

fn machine_load(args: &[&str]) -> Output {
    let output = Command::new(python())
        .arg(script())
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// The control group the /proc folders of [`proc_folder`] put the sampler in.
const GROUP: &str = "system.slice/runner.service";

/// Says in `proc` that the system has been up `uptime` seconds, and in the control groups'
/// folder `cgroups` that the sampler's has used `own` seconds of CPU time.
fn own_cpu(proc: &Path, cgroups: &Path, uptime: u64, own: u64) {
    fs::write(proc.join("uptime"), format!("{uptime}.50 99.00\n")).unwrap();
    let group = cgroups.join(GROUP);
    fs::create_dir_all(&group).unwrap();
    fs::write(
        group.join("cpu.stat"),
        format!("usage_usec {own}000000\nuser_usec 1\nsystem_usec 2\n"),
    )
    .unwrap();
}

/// A /proc folder with two CPUs, `busy` and `idle` ticks spread over the fields that count
/// as busy and as waiting, `load` as the 1-minute load average and `available` KiB of
/// 16 GiB free.
fn proc_folder(root: &Path, load: &str, busy: u64, idle: u64, available: u64) {
    fs::create_dir_all(root).unwrap();
    fs::write(
        root.join("loadavg"),
        format!("{load} 2.00 1.00 3/400 999\n"),
    )
    .unwrap();
    fs::write(root.join("uptime"), "100.00 99.00\n").unwrap();
    fs::create_dir_all(root.join("self")).unwrap();
    fs::write(root.join("self/cgroup"), format!("0::/{GROUP}\n")).unwrap();
    // user nice system idle iowait irq softirq steal guest guest_nice: guest ticks are
    // already in user's, so they are not counted twice.
    let (user, iowait) = (busy - 3, idle / 4);
    fs::write(
        root.join("stat"),
        format!(
            "cpu  {user} 1 1 {} {iowait} 0 1 0 50 0\n\
             cpu0 1 0 0 1 0 0 0 0 0 0\ncpu1 1 0 0 1 0 0 0 0 0 0\nintr 1 2 3\n",
            idle - iowait
        ),
    )
    .unwrap();
    fs::write(
        root.join("meminfo"),
        format!("MemTotal:       16777216 kB\nMemFree: 1 kB\nMemAvailable:   {available} kB\n"),
    )
    .unwrap();
}

fn sample(log: &Path, proc: &Path) {
    machine_load(&[
        "sample",
        log.to_str().unwrap(),
        "--samples",
        "1",
        "--proc",
        proc.to_str().unwrap(),
        "--cgroups",
        proc.with_file_name("cgroup").to_str().unwrap(),
    ]);
}

fn summary(log: &Path) -> String {
    let output = machine_load(&["summary", log.to_str().unwrap()]);
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn samples_are_appended_and_summarized_as_load_cpu_busy_share_and_peak_memory() {
    let directory = tempfile::tempdir().unwrap();
    let (proc, log) = (directory.path().join("proc"), directory.path().join("load"));
    proc_folder(&proc, "4.00", 1000, 1000, 8 * 1024 * 1024);
    sample(&log, &proc);
    // 300 of the next 400 ticks busy: 75% of two CPUs.
    proc_folder(&proc, "12.50", 1300, 1100, 4 * 1024 * 1024);
    sample(&log, &proc);
    // 100 of the next 400 busy: 25%.
    proc_folder(&proc, "2.00", 1400, 1400, 12 * 1024 * 1024);
    sample(&log, &proc);

    let lines = fs::read_to_string(&log).unwrap();
    let first = lines.lines().next().unwrap();
    let fields: Vec<_> = first.split(' ').collect();
    assert_eq!(
        fields[1..],
        [
            "4.0", "2", "1000", "2000", "8388608", "16777216", "-", "100.0"
        ]
    );

    let text = summary(&log);
    assert!(text.starts_with("Machine load: 3 samples over "), "{text}");
    assert!(text.contains("Load average 6.2 mean, 12.5 peak."), "{text}");
    assert!(
        text.contains("CPUs busy 50% mean (1.0 of 2), 75% peak (1.5)."),
        "{text}"
    );
    assert!(
        text.contains("Memory in use 12.0 GiB peak of 16.0 GiB."),
        "{text}"
    );
    // No control group's CPU time was there to read.
    assert!(!text.contains("The gate itself"), "{text}");
}

/// The PC's figures count the VM and agents' builds, so the summary also says how many CPUs
/// the gate used itself: those of the control group the sampler runs in. Each stretch counts
/// for as long as it was, and a sample that could not say is left out.
#[test]
fn the_gates_own_cpus_are_told_apart_from_the_machines() {
    let directory = tempfile::tempdir().unwrap();
    let path = |name: &str| directory.path().join(name);
    let (proc, cgroups, log) = (path("proc"), path("cgroup"), path("load"));
    proc_folder(&proc, "4.00", 1000, 1000, 8 * 1024 * 1024);
    own_cpu(&proc, &cgroups, 1000, 500);
    sample(&log, &proc);
    // 300 CPU seconds in 30: 10 CPUs.
    own_cpu(&proc, &cgroups, 1030, 800);
    sample(&log, &proc);
    fs::remove_dir_all(&cgroups).unwrap();
    sample(&log, &proc);
    // 1,440 in 90: 16 CPUs.
    own_cpu(&proc, &cgroups, 1120, 2240);
    sample(&log, &proc);

    let text = summary(&log);
    assert!(
        text.contains("The gate itself used 14.5 CPUs mean, 16.0 peak."),
        "{text}"
    );
}

#[test]
fn a_line_cut_short_is_skipped_and_too_few_samples_say_so() {
    let directory = tempfile::tempdir().unwrap();
    let (proc, log) = (directory.path().join("proc"), directory.path().join("load"));
    assert_eq!(summary(&log), "Machine load: no samples were taken.\n");
    proc_folder(&proc, "1.00", 1000, 1000, 8 * 1024 * 1024);
    sample(&log, &proc);
    let mut text = fs::read_to_string(&log).unwrap();
    // The sampler was killed mid-write: half a line, and one of words.
    text.push_str("1700000000 3.0 2\nnot a sample at all x y z\n");
    fs::write(&log, text).unwrap();
    assert_eq!(summary(&log), "Machine load: no samples were taken.\n");
}
