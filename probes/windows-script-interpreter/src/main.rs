//! Probe for issue #980: starts an interpreter the way climon2 will start a
//! transport plugin on Windows, and records what happens. Throwaway code.
//!
//!   scriptprobe pathwalk <name.exe>...
//!   scriptprobe inspect <path>...
//!   scriptprobe run --exe <full path> --script <path> --job attr|assign|none
//!       --end job|hostkill|stdin [--mode raw|reconfigure] [--cwd <dir>]
//!       [--timeout <seconds>] [--no-handle-list] [--label <text>]
//!
//! `run` starts `host` (this program again) and copies its JSON lines, so that
//! it can end the host with TerminateProcess and see what outlives it.

mod ffi;
mod files;

use ffi::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ")
}

fn emit(value: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

fn last_error() -> u32 {
    unsafe { GetLastError() }
}

struct Args(HashMap<String, String>);

impl Args {
    fn parse(list: &[String]) -> Args {
        let mut map = HashMap::new();
        let mut index = 0;
        while index < list.len() {
            let key = list[index].trim_start_matches("--").to_string();
            if key == "no-handle-list" {
                map.insert(key, String::from("1"));
                index += 1;
            } else {
                map.insert(key, list.get(index + 1).cloned().unwrap_or_default());
                index += 2;
            }
        }
        Args(map)
    }
    fn get(&self, key: &str, default: &str) -> String {
        self.0.get(key).cloned().unwrap_or_else(|| default.to_string())
    }
}

// ---- processes and windows -------------------------------------------------

#[derive(Clone)]
struct Proc {
    pid: u32,
    ppid: u32,
    name: String,
}

fn snapshot() -> Vec<Proc> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut entry);
        while more != 0 {
            out.push(Proc {
                pid: entry.th32ProcessID,
                ppid: entry.th32ParentProcessID,
                name: from_wide(&entry.szExeFile),
            });
            more = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    out
}

fn image_path(pid: u32) -> String {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return format!("(open error {})", last_error());
        }
        let mut buffer = [0u16; 1024];
        let mut size = 1024u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 {
            return String::from("(no image name)");
        }
        from_wide(&buffer)
    }
}

/// `root` and every process below it, in breadth-first order.
fn tree(all: &[Proc], root: u32, before: &HashSet<u32>) -> Vec<Proc> {
    let mut out: Vec<Proc> = all.iter().filter(|p| p.pid == root).cloned().collect();
    let mut index = 0;
    while index < out.len() {
        let parent = out[index].pid;
        for candidate in all {
            // A process that was there before the start cannot be a descendant;
            // its parent's process ID was reused.
            if candidate.ppid == parent
                && !before.contains(&candidate.pid)
                && !out.iter().any(|p| p.pid == candidate.pid)
            {
                out.push(candidate.clone());
            }
        }
        index += 1;
    }
    out
}

struct Window {
    hwnd: isize,
    pid: u32,
    class: String,
    title: String,
}

unsafe extern "system" fn collect_window(hwnd: isize, param: isize) -> BOOL {
    if IsWindowVisible(hwnd) != 0 {
        let list = &mut *(param as *mut Vec<Window>);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let mut class = [0u16; 256];
        let mut title = [0u16; 256];
        GetClassNameW(hwnd, class.as_mut_ptr(), 256);
        GetWindowTextW(hwnd, title.as_mut_ptr(), 256);
        list.push(Window { hwnd, pid, class: from_wide(&class), title: from_wide(&title) });
    }
    1
}

fn visible_windows() -> Vec<Window> {
    let mut list: Vec<Window> = Vec::new();
    unsafe { EnumWindows(collect_window, &mut list as *mut _ as isize) };
    list
}

// ---- tracked processes -----------------------------------------------------

struct Tracked {
    label: String,
    pid: u32,
    handle: HANDLE,
}

fn track(label: &str, pid: u32) -> Tracked {
    let access = SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_DUP_HANDLE;
    let mut handle = unsafe { OpenProcess(access, 0, pid) };
    if handle == 0 {
        handle = unsafe { OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    }
    Tracked { label: label.to_string(), pid, handle }
}

fn alive(tracked: &[Tracked]) -> Value {
    let list: Vec<Value> = tracked
        .iter()
        .map(|t| {
            let state = if t.handle == 0 {
                json!("could not be opened")
            } else if unsafe { WaitForSingleObject(t.handle, 0) } == WAIT_TIMEOUT {
                json!("alive")
            } else {
                let mut code = 0;
                unsafe { GetExitCodeProcess(t.handle, &mut code) };
                json!(format!("ended, exit code {code}"))
            };
            json!({"label": t.label, "pid": t.pid, "state": state})
        })
        .collect();
    json!(list)
}

fn kill_all(tracked: &[Tracked]) {
    for t in tracked {
        if t.handle != 0 {
            unsafe { TerminateProcess(t.handle, 99) };
        }
    }
}

fn in_job(tracked: &Tracked, job: HANDLE) -> Value {
    if tracked.handle == 0 {
        return json!("could not be opened");
    }
    let mut result = 0;
    if unsafe { IsProcessInJob(tracked.handle, job, &mut result) } == 0 {
        return json!(format!("error {}", last_error()));
    }
    json!(result != 0)
}

/// Whether `tracked` holds a handle to the same file object as `marker`.
fn holds_marker(tracked: &Tracked, marker: HANDLE) -> Value {
    if tracked.handle == 0 {
        return json!("could not be opened");
    }
    let (mut tried, mut found) = (0, Vec::new());
    for value in (4..=0x10000isize).step_by(4) {
        let mut copy = 0;
        let ok = unsafe {
            DuplicateHandle(tracked.handle, value, GetCurrentProcess(), &mut copy, 0, 0, DUPLICATE_SAME_ACCESS)
        };
        if ok == 0 {
            continue;
        }
        tried += 1;
        if unsafe { CompareObjectHandles(copy, marker) } != 0 {
            found.push(format!("0x{value:X}"));
        }
        unsafe { CloseHandle(copy) };
    }
    json!({"handles_examined": tried, "handles_to_the_marker": found})
}

// ---- the host --------------------------------------------------------------

fn pipe(parent_reads: bool) -> (HANDLE, HANDLE) {
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (mut read, mut write) = (0, 0);
    assert!(unsafe { CreatePipe(&mut read, &mut write, &sa, 0) } != 0);
    // Only the child's end stays inheritable.
    let parent = if parent_reads { read } else { write };
    unsafe { SetHandleInformation(parent, HANDLE_FLAG_INHERIT, 0) };
    (read, write)
}

fn reader(stream: &'static str, handle: HANDLE, sender: mpsc::Sender<(&'static str, Vec<u8>)>) {
    std::thread::spawn(move || {
        let mut file = unsafe { File::from_raw_handle(handle as *mut c_void) };
        let mut buffer = [0u8; 65536];
        loop {
            match file.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(count) => {
                    if sender.send((stream, buffer[..count].to_vec())).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = sender.send((stream, Vec::new()));
    });
}

struct Output {
    receiver: mpsc::Receiver<(&'static str, Vec<u8>)>,
    started: Instant,
    stdout: Vec<u8>,
    stdout_closed: bool,
}

impl Output {
    /// Records whatever arrives within `wait`; returns false when nothing did.
    fn pump(&mut self, wait: Duration) -> bool {
        match self.receiver.recv_timeout(wait) {
            Ok((stream, bytes)) => {
                let at = self.started.elapsed().as_millis() as u64;
                if bytes.is_empty() {
                    if stream == "stdout" {
                        self.stdout_closed = true;
                    }
                    emit(json!({"ev": "stream-closed", "stream": stream, "t_ms": at}));
                } else {
                    emit(json!({
                        "ev": "out", "stream": stream, "t_ms": at,
                        "hex": hex(&bytes), "text": String::from_utf8_lossy(&bytes),
                    }));
                    if stream == "stdout" {
                        self.stdout.extend_from_slice(&bytes);
                    }
                }
                true
            }
            Err(_) => false,
        }
    }
    fn lines(&self) -> Vec<&[u8]> {
        let mut lines: Vec<&[u8]> = self.stdout.split(|&b| b == b'\n').collect();
        lines.pop(); // what follows the last newline is not a whole line
        lines
    }
    fn pump_for(&mut self, total: Duration) {
        let until = Instant::now() + total;
        while Instant::now() < until {
            self.pump(Duration::from_millis(50));
        }
    }
}

fn host(args: &Args) {
    let exe = args.get("exe", "");
    let script = args.get("script", "");
    let job_variant = args.get("job", "assign");
    let end = args.get("end", "job");
    let timeout = Duration::from_secs(args.get("timeout", "30").parse().unwrap_or(30));
    let handle_list = args.0.get("no-handle-list").is_none();
    std::env::set_var("PROBE_MODE", args.get("mode", "raw"));

    let mut self_in_any_job = 0;
    unsafe { IsProcessInJob(GetCurrentProcess(), 0, &mut self_in_any_job) };
    emit(json!({
        "ev": "setup", "label": args.get("label", ""), "host_pid": unsafe { GetCurrentProcessId() },
        "host_in_a_job": self_in_any_job != 0, "exe": exe, "script": script, "job": job_variant,
        "end": end, "mode": args.get("mode", "raw"), "handle_list": handle_list,
        "user_sid": files::current_user_sid(),
    }));

    // File redirection (measurement 12): the host makes a.txt; the script reads it
    // and writes b.txt beside it.
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let probe_folder = format!("{local}\\climon2-probe");
    let _ = std::fs::create_dir_all(&probe_folder);
    let _ = std::fs::remove_file(format!("{probe_folder}\\b.txt"));
    let _ = std::fs::write(format!("{probe_folder}\\a.txt"), "written by the host\n");

    // An inheritable handle that is not in the handle list (measurement 9).
    let marker_path = format!("{probe_folder}\\marker-{}.txt", unsafe { GetCurrentProcessId() });
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let marker = unsafe {
        CreateFileW(wide(&marker_path).as_ptr(), GENERIC_READ | GENERIC_WRITE, 7, &sa, CREATE_ALWAYS, 0, 0)
    };
    assert!(marker != INVALID_HANDLE_VALUE, "marker file: error {}", last_error());

    let (stdin_read, stdin_write) = pipe(false);
    let (stdout_read, stdout_write) = pipe(true);
    let (stderr_read, stderr_write) = pipe(true);

    let job = unsafe { CreateJobObjectW(null(), null()) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // JobObjectExtendedLimitInformation = 9. Breakaway is not allowed: its flags are unset.
    let set = unsafe {
        SetInformationJobObject(
            job,
            9,
            &limits as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    assert!(job != 0 && set != 0, "job: error {}", last_error());

    let before_processes: HashSet<u32> = snapshot().iter().map(|p| p.pid).collect();
    let before_windows: HashSet<isize> = visible_windows().iter().map(|w| w.hwnd).collect();

    // The attribute list: the three pipe ends, and in one variant the job.
    let handles = [stdin_read, stdout_write, stderr_write];
    let jobs = [job];
    let count = handle_list as u32 + (job_variant == "attr") as u32;
    let mut size = 0usize;
    unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size) };
    let mut attribute_buffer = vec![0u8; size.max(8)];
    let attributes = attribute_buffer.as_mut_ptr() as *mut c_void;
    unsafe {
        if count > 0 {
            assert!(InitializeProcThreadAttributeList(attributes, count, 0, &mut size) != 0);
        }
        if handle_list {
            assert!(UpdateProcThreadAttribute(
                attributes, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                handles.as_ptr() as *const c_void, std::mem::size_of_val(&handles), null_mut(), null_mut(),
            ) != 0);
        }
        if job_variant == "attr" {
            assert!(UpdateProcThreadAttribute(
                attributes, 0, PROC_THREAD_ATTRIBUTE_JOB_LIST,
                jobs.as_ptr() as *const c_void, std::mem::size_of_val(&jobs), null_mut(), null_mut(),
            ) != 0);
        }
    }
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = stdin_read;
    startup.StartupInfo.hStdOutput = stdout_write;
    startup.StartupInfo.hStdError = stderr_write;
    startup.lpAttributeList = if count > 0 { attributes } else { null_mut() };

    let command_line = format!("\"{exe}\" \"{script}\" serve");
    let mut command_wide = wide(&command_line);
    let cwd = args.get("cwd", ".");
    let mut flags = CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT;
    if job_variant == "assign" {
        flags |= CREATE_SUSPENDED;
    }
    let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let started = Instant::now();
    let created = unsafe {
        CreateProcessW(
            wide(&exe).as_ptr(), command_wide.as_mut_ptr(), null(), null(), 1, flags, null(),
            wide(&cwd).as_ptr(), &startup.StartupInfo, &mut info,
        )
    };
    let create_error = last_error();
    emit(json!({
        "ev": "start", "command_line": command_line, "cwd": cwd, "ok": created != 0,
        "win32_error": if created != 0 { Value::Null } else { json!(create_error) },
        "pid": info.dwProcessId,
    }));
    if created == 0 {
        let _ = std::fs::remove_file(&marker_path);
        return;
    }
    if job_variant == "assign" {
        let assigned = unsafe { AssignProcessToJobObject(job, info.hProcess) };
        let assign_error = last_error();
        let resumed = unsafe { ResumeThread(info.hThread) };
        emit(json!({
            "ev": "assign", "ok": assigned != 0,
            "win32_error": if assigned != 0 { Value::Null } else { json!(assign_error) },
            "resume_thread_returned": resumed,
        }));
    }
    unsafe {
        CloseHandle(stdin_read);
        CloseHandle(stdout_write);
        CloseHandle(stderr_write);
    }

    let (sender, receiver) = mpsc::channel();
    reader("stdout", stdout_read, sender.clone());
    reader("stderr", stderr_read, sender);
    let mut output = Output { receiver, started, stdout: Vec::new(), stdout_closed: false };
    let mut stdin = Some(unsafe { File::from_raw_handle(stdin_write as *mut c_void) });
    let wrote = stdin.as_mut().unwrap().write_all(b"{\"probe\":\"request \xc3\xa9\"}\n");
    emit(json!({"ev": "request-written", "ok": wrote.is_ok()}));

    // The conversation: three lines, or the child's exit, or the timeout.
    let mut exited = None;
    while output.lines().len() < 3 && started.elapsed() < timeout && !output.stdout_closed {
        output.pump(Duration::from_millis(50));
        if exited.is_none() && unsafe { WaitForSingleObject(info.hProcess, 0) } != WAIT_TIMEOUT {
            let mut code = 0;
            unsafe { GetExitCodeProcess(info.hProcess, &mut code) };
            exited = Some(code);
            emit(json!({
                "ev": "started-process-exited", "exit_code": code,
                "exit_code_hex": format!("0x{code:08X}"), "seen_by_t_ms": started.elapsed().as_millis() as u64,
            }));
            output.pump_for(Duration::from_millis(500));
            break;
        }
    }
    if exited.is_none() && unsafe { WaitForSingleObject(info.hProcess, 500) } != WAIT_TIMEOUT {
        let mut code = 0;
        unsafe { GetExitCodeProcess(info.hProcess, &mut code) };
        exited = Some(code);
        emit(json!({
            "ev": "started-process-exited", "exit_code": code,
            "exit_code_hex": format!("0x{code:08X}"), "seen_by_t_ms": started.elapsed().as_millis() as u64,
        }));
    }
    let lines: Vec<Vec<u8>> = output.lines().iter().map(|line| line.to_vec()).collect();
    emit(json!({
        "ev": "conversation", "whole_lines": lines.len(),
        "timed_out": lines.len() < 3 && exited.is_none() && !output.stdout_closed,
        "lines_hex": lines.iter().map(|line| hex(line)).collect::<Vec<_>>(),
        "line_endings": lines.iter().map(|line| if line.ends_with(b"\r") { "CR LF" } else { "LF" }).collect::<Vec<_>>(),
    }));
    let parse = |index: usize| -> Value {
        lines.get(index).and_then(|line| serde_json::from_slice(line).ok()).unwrap_or(Value::Null)
    };
    let (first, third) = (parse(0), parse(2));
    let answering_pid = first["pid"].as_u64().map(|pid| pid as u32);
    let grandchild_pid = third["grandchild"].as_u64().map(|pid| pid as u32);

    std::thread::sleep(Duration::from_millis(700));
    let all = snapshot();
    let descendants = tree(&all, info.dwProcessId, &before_processes);
    let mut tracked = vec![Tracked { label: "started".into(), pid: info.dwProcessId, handle: info.hProcess }];
    if let Some(pid) = answering_pid {
        tracked.push(track("answering", pid));
    }
    if let Some(pid) = grandchild_pid {
        tracked.push(track("grandchild", pid));
    }
    for process in &descendants {
        if !tracked.iter().any(|t| t.pid == process.pid) {
            tracked.push(track(&format!("descendant {}", process.name), process.pid));
        }
    }
    emit(json!({
        "ev": "who-answers", "started_pid": info.dwProcessId, "answering_pid": answering_pid,
        "answering_is_the_started_process": answering_pid.map(|pid| pid == info.dwProcessId),
        "grandchild_pid": grandchild_pid,
        "tree": descendants.iter().map(|p| json!({
            "pid": p.pid, "ppid": p.ppid, "name": p.name, "image": image_path(p.pid),
        })).collect::<Vec<_>>(),
        "new_processes_outside_the_tree": all.iter()
            .filter(|p| !before_processes.contains(&p.pid) && !descendants.iter().any(|d| d.pid == p.pid))
            .map(|p| json!({"pid": p.pid, "ppid": p.ppid, "name": p.name, "image": image_path(p.pid)}))
            .collect::<Vec<_>>(),
    }));
    emit(json!({
        "ev": "job-membership",
        "in_the_hosts_job": tracked.iter()
            .map(|t| json!({"label": t.label, "pid": t.pid, "in_job": in_job(t, job)}))
            .collect::<Vec<_>>(),
        "in_any_job": tracked.iter()
            .map(|t| json!({"label": t.label, "pid": t.pid, "in_job": in_job(t, 0)}))
            .collect::<Vec<_>>(),
    }));
    let tree_pids: HashSet<u32> = tracked.iter().map(|t| t.pid).collect();
    emit(json!({
        "ev": "windows",
        "new_visible_windows": visible_windows().iter()
            .filter(|w| !before_windows.contains(&w.hwnd))
            .map(|w| json!({
                "pid": w.pid, "in_the_tree": tree_pids.contains(&w.pid), "image": image_path(w.pid),
                "class": w.class, "title": w.title,
            }))
            .collect::<Vec<_>>(),
        "visible_windows_of_the_tree": visible_windows().iter().filter(|w| tree_pids.contains(&w.pid)).count(),
    }));
    emit(json!({
        "ev": "handles",
        "marker": tracked.iter()
            .map(|t| json!({"label": t.label, "pid": t.pid, "result": holds_marker(t, marker)}))
            .collect::<Vec<_>>(),
    }));

    // Where b.txt landed.
    let mut redirected = Vec::new();
    if let Ok(packages) = std::fs::read_dir(format!("{local}\\Packages")) {
        for package in packages.flatten() {
            let candidate = package.path().join("LocalCache\\Local\\climon2-probe\\b.txt");
            if candidate.exists() {
                redirected.push(candidate.to_string_lossy().to_string());
                let _ = std::fs::remove_file(&candidate);
            }
        }
    }
    emit(json!({
        "ev": "files", "script_says": third["files"],
        "b_at_the_real_path": std::path::Path::new(&format!("{probe_folder}\\b.txt")).exists(),
        "b_in_a_package_folder": redirected,
    }));

    emit(json!({"ev": "before-end", "alive": alive(&tracked)}));
    match end.as_str() {
        "job" => {
            let ok = unsafe { TerminateJobObject(job, 1) };
            std::thread::sleep(Duration::from_secs(1));
            emit(json!({"ev": "end", "kind": "the host terminates the job", "call_ok": ok != 0,
                "alive_after_1s": alive(&tracked)}));
        }
        "stdin" => {
            drop(stdin.take());
            output.pump_for(Duration::from_secs(1));
            let saw_eof = output.lines().iter().any(|line| line.windows(5).any(|w| w == b"\"eof\""));
            emit(json!({"ev": "end", "kind": "the host closes only stdin",
                "script_reported_end_of_file": saw_eof, "alive_after_1s": alive(&tracked)}));
            output.pump_for(Duration::from_secs(4));
            emit(json!({"ev": "end-later", "kind": "5 s after closing stdin", "alive": alive(&tracked)}));
            unsafe { TerminateJobObject(job, 1) };
            std::thread::sleep(Duration::from_secs(1));
            emit(json!({"ev": "end-later", "kind": "then the host terminates the job",
                "alive_after_1s": alive(&tracked)}));
        }
        "hostkill" => {
            emit(json!({"ev": "ready-to-be-killed",
                "pids": tracked.iter().map(|t| json!({"label": t.label, "pid": t.pid})).collect::<Vec<_>>()}));
            loop {
                output.pump(Duration::from_millis(200));
            }
        }
        _ => {}
    }
    kill_all(&tracked);
    let _ = std::fs::remove_file(&marker_path);
    std::thread::sleep(Duration::from_millis(300));
    emit(json!({"ev": "cleanup", "alive": alive(&tracked)}));
}

/// Starts the host, copies its lines, and for `--end hostkill` ends it with
/// TerminateProcess and reports what is alive one second later.
fn supervise(raw: &[String]) {
    let me = std::env::current_exe().unwrap();
    let mut child = std::process::Command::new(me)
        .arg("host")
        .args(raw)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("start the host");
    let reader = BufReader::new(child.stdout.take().unwrap());
    for line in reader.lines().map_while(Result::ok) {
        println!("{line}");
        let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
        if value["ev"] != "ready-to-be-killed" {
            continue;
        }
        let tracked: Vec<Tracked> = value["pids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| track(p["label"].as_str().unwrap(), p["pid"].as_u64().unwrap() as u32))
            .collect();
        let _ = child.kill(); // TerminateProcess
        let _ = child.wait();
        std::thread::sleep(Duration::from_secs(1));
        emit(json!({"ev": "end", "kind": "the host is ended with TerminateProcess",
            "alive_after_1s": alive(&tracked)}));
        kill_all(&tracked);
        std::thread::sleep(Duration::from_millis(300));
        emit(json!({"ev": "cleanup", "alive": alive(&tracked)}));
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let _ = std::fs::remove_file(format!("{local}\\climon2-probe\\marker-{}.txt", child.id()));
        break;
    }
    let _ = child.wait();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("pathwalk") => emit(files::pathwalk(&args[1..])),
        Some("inspect") => {
            let user = files::current_user_sid();
            for path in &args[1..] {
                emit(json!({"ev": "inspect", "result": files::inspect(path, &user)}));
            }
        }
        Some("run") => supervise(&args[1..]),
        Some("host") => host(&Args::parse(&args[1..])),
        _ => eprintln!("usage: scriptprobe pathwalk|inspect|run ... (see src/main.rs)"),
    }
}
