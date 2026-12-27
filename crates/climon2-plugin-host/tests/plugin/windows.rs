//! The Plugin layer of the scenarios that only Windows has: WPLG-01 from
//! the start on, WPLG-03, WPLG-04 and WPLG-05, and the blanket check for
//! windows. WPLG-06 is the scenarios of `stopping.rs`, and WIRE-15 those of
//! `host_gone.rs`, run on Windows.
use crate::{
    host_gone::Host,
    support::{Scenario, sentence},
    system,
};
use climon2_plugin_host::{FIRST_DELAY, Serving, Standing};
use climon2_plugin_stand_in::{Behaviour, Stop};
use std::{
    fs, io,
    net::TcpListener,
    os::windows::{
        io::{AsRawHandle, AsRawSocket, FromRawHandle, OwnedHandle, RawHandle},
        process::CommandExt,
    },
    panic::{AssertUnwindSafe, catch_unwind},
    process::{Child, Command, Stdio},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, FALSE, HANDLE_FLAG_INHERIT, SetHandleInformation},
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
            JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        },
        Threading::{CREATE_NEW_CONSOLE, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP, WS_VISIBLE},
};

const REFUSED: i32 = ERROR_ACCESS_DENIED as i32;

fn succeeded(result: i32) {
    assert_ne!(result, FALSE, "{}", io::Error::last_os_error());
}

/// WPLG-01: with files of the plugin's name that a shell would run beside
/// it, the `.exe` is what runs, by its full path. Without it nothing does.
#[test]
fn wplg_01_only_the_exe_is_ever_started() {
    let scenario = Scenario::installed();
    let marker = scenario.plugins().join("made");
    let file = |extension| {
        let file = format!("climon2-transport-foo.{extension}");
        scenario.plugins().join(file)
    };
    for extension in ["cmd", "bat", "ps1", "py"] {
        let script = format!("echo made> \"{}\"\r\n", marker.display());
        fs::write(file(extension), script).unwrap();
    }
    scenario.stand_in.place(&file("com"));

    let (mut plugin, run) = scenario.loaded();
    assert_eq!(run.started().program, file("exe"));
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
    run.wait_until_gone();

    fs::remove_file(file("exe")).unwrap();
    let plugin = scenario.start(Serving::Hub);
    assert_eq!(sentence(&plugin), "not installed");
    assert_eq!(scenario.stand_in.runs().len(), 1);
    assert!(!marker.exists());
}

/// WPLG-01: a file that Windows cannot run is a failed start: the plugin is
/// not loaded, no box asks the user about it, and it is not tried again.
#[test]
fn wplg_01_a_file_windows_cannot_run_leaves_the_plugin_not_loaded() {
    let scenario = Scenario::installed();
    let executable = scenario.plugins().join("climon2-transport-foo.exe");
    for contents in ["", "this is no program", "MZ"] {
        fs::write(&executable, contents).unwrap();
        let plugin = scenario.start(Serving::Hub);
        assert_eq!(sentence(&plugin), "it exited unexpectedly", "{contents:?}");
        assert!(plugin.finished());
    }
    assert!(scenario.never_started());
}

/// A job that lets what is in it break away, unlike a plugin's own.
struct LooseJob(OwnedHandle);

impl LooseJob {
    fn new() -> Self {
        // An unnamed job with the default security.
        let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        assert!(!raw.is_null(), "{}", io::Error::last_os_error());
        // A new handle nothing else owns.
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        // The information is the structure of its class, with its size.
        succeeded(unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        });
        Self(job)
    }

    fn take(&self, child: &Child) {
        // Both handles are open.
        succeeded(unsafe {
            AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle())
        });
    }

    fn holds(&self, pid: u32) -> bool {
        let process = system::open(pid, PROCESS_QUERY_LIMITED_INFORMATION).unwrap();
        let mut inside = FALSE;
        // Both handles are open; the call writes one BOOL.
        succeeded(unsafe {
            IsProcessInJob(process.as_raw_handle(), self.0.as_raw_handle(), &mut inside)
        });
        inside != FALSE
    }
}

/// WPLG-03: the host is in a job that lets its processes break away. What
/// the plugin starts cannot, so the plugin is in a job of its own as well,
/// inside its host's. The host's end by `TerminateProcess` ends it all,
/// though neither the plugin nor its child ends by itself.
#[test]
fn wplg_03_a_plugins_job_is_inside_its_hosts_and_nothing_leaves_it() {
    let scenario = Scenario::installed();
    let behaviour = Behaviour::exact().stop(Stop::Ignores).breaking_away();
    scenario.stand_in.next(behaviour);
    let job = LooseJob::new();
    let host = Host::start_held(Host::command(&scenario, &["foo"]), |host| job.take(host));
    let run = scenario.stand_in.wait_for_run(1);
    assert_eq!(run.wait_until_held_in(), REFUSED);
    let child = run.wait_for_child();
    assert!(job.holds(run.started().pid));
    assert!(job.holds(child.pid()));

    host.kill();
    run.wait_until_gone();
    child.wait_until_gone();
}

/// WPLG-03: a plugin crashes while its child lives. The child is gone
/// before the plugin is started again.
#[test]
fn wplg_03_a_crashed_plugins_child_never_runs_beside_its_replacement() {
    let mut scenario = Scenario::installed();
    scenario.stand_in.next(Behaviour::exact().breaking_away());
    let (mut plugin, run) = scenario.loaded();
    assert_eq!(run.wait_until_held_in(), REFUSED);
    let child = run.wait_for_child();

    run.crash();
    scenario.until(&mut plugin, "the crash to be seen", |plugin, _| {
        matches!(plugin.standing(), Standing::Restarting(_))
    });
    // The clock has not moved, so nothing was started again yet.
    child.wait_until_gone();
    assert_eq!(scenario.stand_in.runs().len(), 1);

    scenario.later(FIRST_DELAY);
    scenario.until(&mut plugin, "the replacement to run", |_, _| {
        scenario.stand_in.runs().len() == 2
    });
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}

/// WPLG-04: the host holds a lock, a socket and a key file by handles that
/// a process it starts could inherit. Neither the plugin nor its child has
/// one of them.
#[test]
fn wplg_04_nothing_else_of_its_hosts_reaches_a_plugin_or_its_child() {
    let scenario = Scenario::installed();
    let lock = fs::File::create(scenario.elsewhere().join("lock")).unwrap();
    lock.lock().unwrap();
    let key = fs::File::create(scenario.elsewhere().join("key")).unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let held: [RawHandle; 3] = [
        lock.as_raw_handle(),
        key.as_raw_handle(),
        socket.as_raw_socket() as RawHandle,
    ];
    for handle in held {
        // The handle is open.
        succeeded(unsafe {
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)
        });
    }
    scenario.stand_in.next(Behaviour::exact().with_child());
    let (mut plugin, run) = scenario.loaded();
    let child = run.wait_for_child();
    for handle in held {
        // The control: this process has it.
        assert!(system::holds(std::process::id(), handle));
        assert!(!system::holds(run.started().pid, handle));
        assert!(!system::holds(child.pid(), handle));
    }
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}

/// WPLG-05: the plugin's console is its own, has no window, and is shared
/// by what the plugin starts and by nothing else. That neither reads the
/// user's keys nor writes to a monitor's screen is the Monitor layer's.
#[test]
fn wplg_05_a_plugin_has_a_console_of_its_own_with_no_window() {
    let scenario = Scenario::installed();
    scenario.stand_in.next(Behaviour::exact().with_child());
    let (mut plugin, run) = scenario.loaded();
    let child = run.wait_for_child();
    let pid = run.started().pid;
    let console = run.started().console;
    assert!(!console.window);
    assert_eq!(console.shared_with, [pid]);
    let mut both = [pid, child.pid()];
    both.sort_unstable();
    assert!(!child.console().window);
    assert_eq!(child.console().shared_with, both);
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}

/// The blanket checks fail the scenario of a plugin whose console has a
/// window. The plugin itself says so, because the window can be a terminal
/// program's.
#[test]
fn a_plugin_with_a_window_fails_its_scenario() {
    let scenario = Scenario::installed();
    let program = scenario.plugins().join("climon2-transport-foo.exe");
    let mut command = Command::new(program);
    command.arg("serve").creation_flags(CREATE_NEW_CONSOLE);
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let run = scenario.stand_in.wait_for_run(1);
    child.kill().unwrap();
    child.wait().unwrap();
    run.wait_until_gone();
    let failed = catch_unwind(AssertUnwindSafe(|| drop(scenario))).unwrap_err();
    let said = failed.downcast_ref::<String>().unwrap();
    assert!(said.starts_with("a console window was shown"), "{said}");
}

/// They see a window that a program opens itself: here one of this test's.
#[test]
fn a_window_on_the_desktop_is_seen_by_its_programs_folder() {
    let program = std::env::current_exe().unwrap().canonicalize().unwrap();
    let folder = program.parent().unwrap();
    let kind = "STATIC\0".encode_utf16().collect::<Vec<u16>>();
    // A NUL-terminated class of the system's own, and nothing else that
    // has to be valid.
    let window = unsafe {
        CreateWindowExW(
            0,
            kind.as_ptr(),
            ptr::null(),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            1,
            1,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    assert!(!window.is_null(), "{}", io::Error::last_os_error());
    let seen = system::windows(folder);
    // This thread's own window.
    succeeded(unsafe { DestroyWindow(window) });
    assert_eq!(seen, [system::as_a_plugin(&program)]);
}
