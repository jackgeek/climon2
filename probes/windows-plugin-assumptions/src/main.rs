//! Probe for issue #976: starts a stand-in plugin the way climon2 will start a
//! transport plugin on Windows, lets it drive children and real provider
//! programs, and records what happens. Throwaway code.
//!
//!   plugprobe run [--outer-job none|plain|kill] [--end job|close|stop|hostkill|none]
//!       [--timeout <seconds>] [--no-handle-list] -- <plugin arguments>
//!   plugprobe cred
//!   plugprobe inspect <path>...
//!   plugprobe pathwalk <name.exe>...
//!
//! Plugin arguments:
//!   --scenario console
//!   --scenario provider --exe <full path> --cmd <command line> --log <prefix>
//!       [--wait-ms <n>] [--ready-text <text>] [--stop break|kill|wait]
//!       [--poll-exe <path> --poll-arg <a>...] [--poll-ms <n>]
//!       [--env K=V]... [--unset K]... [--askpass --answer <text in question>=<answer>...]
//!
//! `run` starts `host` (this program again), which starts `plugin` (again),
//! which starts `child` (again) or a real program. Run with the environment
//! variable PROBE_ASKPASS_PIPE and any other argument, it is the ask-pass helper.

mod base;
mod ffi;
mod files;

pub use base::hex;
use base::*;
use ffi::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::ffi::c_void;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::mem::ManuallyDrop;
use std::os::windows::io::FromRawHandle;
use std::ptr::{null, null_mut};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

#[link(name = "kernel32")]
extern "system" {
    fn GetStdHandle(which: u32) -> HANDLE;
}

struct Args(Vec<(String, String)>);

impl Args {
    fn parse(list: &[String]) -> Args {
        let mut out = Vec::new();
        let mut index = 0;
        while index < list.len() {
            let key = list[index].trim_start_matches("--").to_string();
            if key == "no-handle-list" || key == "askpass" {
                out.push((key, String::from("1")));
                index += 1;
            } else {
                out.push((key, list.get(index + 1).cloned().unwrap_or_default()));
                index += 2;
            }
        }
        Args(out)
    }
    fn get(&self, key: &str, default: &str) -> String {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).unwrap_or_else(|| default.to_string())
    }
    fn all(&self, key: &str) -> Vec<String> {
        self.0.iter().filter(|(k, _)| k == key).map(|(_, v)| v.clone()).collect()
    }
    fn has(&self, key: &str) -> bool {
        self.0.iter().any(|(k, _)| k == key)
    }
    fn number(&self, key: &str, default: u64) -> u64 {
        self.get(key, "").parse().unwrap_or(default)
    }
}

// ---- starting a process ----------------------------------------------------

fn inheritable() -> SECURITY_ATTRIBUTES {
    SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    }
}

fn open_inheritable(path: &str, disposition: u32) -> HANDLE {
    let sa = inheritable();
    let handle =
        unsafe { CreateFileW(wide(path).as_ptr(), GENERIC_READ | GENERIC_WRITE, 7, &sa, disposition, 0, 0) };
    assert!(handle != INVALID_HANDLE_VALUE, "open {path}: error {}", last_error());
    handle
}

/// A kill-on-close job. Breakaway is not allowed: its flags are unset.
fn make_job(kill_on_close: bool) -> HANDLE {
    let job = unsafe { CreateJobObjectW(null(), null()) };
    assert!(job != 0, "job: error {}", last_error());
    if kill_on_close {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let set = unsafe {
            SetInformationJobObject(
                job,
                9,
                &limits as *const _ as *const c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        assert!(set != 0, "job limits: error {}", last_error());
    }
    job
}

struct Start {
    exe: String,
    command_line: String,
    flags: u32,
    std: [HANDLE; 3],
    handle_list: bool,
    /// Started suspended, assigned to this job, then resumed. 0 for none.
    job: HANDLE,
    env: Vec<(String, Option<String>)>,
    cwd: Option<String>,
}

struct Started {
    info: PROCESS_INFORMATION,
    assign_error: Option<u32>,
}

fn env_block(changes: &[(String, Option<String>)]) -> Vec<u16> {
    let mut map: BTreeMap<String, String> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().to_string(), v.to_string_lossy().to_string()))
        .collect();
    for (key, value) in changes {
        map.retain(|existing, _| !existing.eq_ignore_ascii_case(key));
        if let Some(value) = value {
            map.insert(key.clone(), value.clone());
        }
    }
    let mut block = Vec::new();
    for (key, value) in map {
        block.extend(format!("{key}={value}").encode_utf16());
        block.push(0);
    }
    block.push(0);
    block
}

fn start(spec: &Start) -> Result<Started, u32> {
    let mut handles: Vec<HANDLE> = Vec::new();
    for handle in spec.std {
        if !handles.contains(&handle) {
            handles.push(handle);
        }
    }
    let count = spec.handle_list as u32;
    let mut size = 0usize;
    unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size) };
    let mut attribute_buffer = vec![0u8; size.max(8)];
    let attributes = attribute_buffer.as_mut_ptr() as *mut c_void;
    if spec.handle_list {
        unsafe {
            assert!(InitializeProcThreadAttributeList(attributes, count, 0, &mut size) != 0);
            assert!(
                UpdateProcThreadAttribute(
                    attributes,
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                    handles.as_ptr() as *const c_void,
                    handles.len() * std::mem::size_of::<HANDLE>(),
                    null_mut(),
                    null_mut(),
                ) != 0
            );
        }
    }
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = spec.std[0];
    startup.StartupInfo.hStdOutput = spec.std[1];
    startup.StartupInfo.hStdError = spec.std[2];
    startup.lpAttributeList = if spec.handle_list { attributes } else { null_mut() };

    let mut command_wide = wide(&spec.command_line);
    let mut flags = spec.flags | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT;
    if spec.job != 0 {
        flags |= CREATE_SUSPENDED;
    }
    let block = env_block(&spec.env);
    let cwd = spec.cwd.as_ref().map(|c| wide(c));
    let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let created = unsafe {
        CreateProcessW(
            wide(&spec.exe).as_ptr(),
            command_wide.as_mut_ptr(),
            null(),
            null(),
            1,
            flags,
            if spec.env.is_empty() { null() } else { block.as_ptr() as *const c_void },
            cwd.as_ref().map_or(null(), |c| c.as_ptr()),
            &startup.StartupInfo,
            &mut info,
        )
    };
    if created == 0 {
        return Err(last_error());
    }
    let mut assign_error = None;
    if spec.job != 0 {
        if unsafe { AssignProcessToJobObject(spec.job, info.hProcess) } == 0 {
            assign_error = Some(last_error());
        }
        unsafe { ResumeThread(info.hThread) };
    }
    Ok(Started { info, assign_error })
}

fn line_reader(stream: &'static str, handle: HANDLE, sender: mpsc::Sender<(&'static str, Option<String>)>) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(unsafe { File::from_raw_handle(handle as *mut c_void) });
        loop {
            let mut line = Vec::new();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let text = String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string();
                    if sender.send((stream, Some(text))).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = sender.send((stream, None));
    });
}

// ---- consoles --------------------------------------------------------------

static WHO: OnceLock<String> = OnceLock::new();
static EXIT_ON_BREAK: OnceLock<bool> = OnceLock::new();

fn who() -> &'static str {
    WHO.get().map(String::as_str).unwrap_or("?")
}

unsafe extern "system" fn on_ctrl(kind: u32) -> BOOL {
    emit(json!({"who": who(), "ev": "ctrl-event-received", "type": kind, "pid": GetCurrentProcessId()}));
    if kind == CTRL_BREAK_EVENT && *EXIT_ON_BREAK.get().unwrap_or(&false) {
        ExitProcess(21);
    }
    1
}

fn console_info() -> Value {
    let hwnd = unsafe { GetConsoleWindow() };
    let mut list = [0u32; 64];
    let count = unsafe { GetConsoleProcessList(list.as_mut_ptr(), 64) } as usize;
    let mut pids: Vec<u32> = list[..count.min(64)].to_vec();
    pids.sort();
    json!({
        "has_console": count > 0,
        "console_window": format!("0x{hwnd:X}"),
        "console_window_visible": hwnd != 0 && unsafe { IsWindowVisible(hwnd) } != 0,
        "processes_on_this_console": pids,
    })
}

fn child(label: &str) {
    let _ = WHO.set(label.to_string());
    let _ = EXIT_ON_BREAK.set(true);
    unsafe { SetConsoleCtrlHandler(Some(on_ctrl), 1) };
    emit(json!({"who": label, "ev": "child-ready", "pid": unsafe { GetCurrentProcessId() }, "console": console_info()}));
    std::thread::sleep(Duration::from_secs(120));
}

// ---- the ask-pass helper and its pipe --------------------------------------

fn askpass_helper(pipe_name: &str, args: &[String]) {
    let message = json!({
        "question": args.first().cloned().unwrap_or_default(),
        "question_hex": hex(args.first().map(String::as_bytes).unwrap_or_default()),
        "arguments": args,
        "pid": unsafe { GetCurrentProcessId() },
        "SSH_ASKPASS_PROMPT": std::env::var("SSH_ASKPASS_PROMPT").ok(),
        "DISPLAY": std::env::var("DISPLAY").ok(),
        "console": console_info(),
    });
    let mut pipe = None;
    for _ in 0..100 {
        match std::fs::OpenOptions::new().read(true).write(true).open(pipe_name) {
            Ok(file) => {
                pipe = Some(file);
                break;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let Some(mut pipe) = pipe else { std::process::exit(1) };
    let _ = pipe.write_all(format!("{message}\n").as_bytes());
    let mut answer = Vec::new();
    let mut byte = [0u8; 1];
    while let Ok(1) = pipe.read(&mut byte) {
        if byte[0] == b'\n' {
            break;
        }
        answer.push(byte[0]);
    }
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(&answer);
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

fn random_hex() -> String {
    use std::hash::{BuildHasher, Hasher};
    let a = std::collections::hash_map::RandomState::new().build_hasher().finish();
    let b = std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("{a:016x}{b:016x}")
}

/// One pipe, one instance, the current user only, remote clients refused.
/// Each connection carries one question and gets one answer.
fn askpass_server(name: String, answers: Vec<(String, String)>) {
    let sddl = format!("D:P(A;;GA;;;{})", files::current_user_sid());
    let mut descriptor = null_mut();
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(&sddl).as_ptr(), 1, &mut descriptor, null_mut())
    };
    assert!(converted != 0, "descriptor: error {}", last_error());
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let pipe = unsafe {
        CreateNamedPipeW(
            wide(&name).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            &sa,
        )
    };
    assert!(pipe != INVALID_HANDLE_VALUE, "named pipe: error {}", last_error());
    emit(json!({"who": "plugin", "ev": "askpass-pipe", "name": name, "descriptor": sddl}));
    std::thread::spawn(move || {
        let mut file = ManuallyDrop::new(unsafe { File::from_raw_handle(pipe as *mut c_void) });
        loop {
            if unsafe { ConnectNamedPipe(pipe, null_mut()) } == 0 && last_error() != 535 {
                break;
            }
            let mut line = Vec::new();
            let mut byte = [0u8; 1];
            while let Ok(1) = file.read(&mut byte) {
                if byte[0] == b'\n' {
                    break;
                }
                line.push(byte[0]);
            }
            let message: Value = serde_json::from_slice(&line).unwrap_or(Value::Null);
            let question = message["question"].as_str().unwrap_or_default().to_string();
            let answer = answers.iter().find(|(text, _)| question.contains(text.as_str()));
            emit(json!({
                "who": "plugin", "ev": "askpass-question", "from_helper": message,
                "answered": answer.is_some(), "matched": answer.map(|(text, _)| text.clone()),
            }));
            let reply = answer.map(|(_, reply)| reply.clone()).unwrap_or_default();
            let _ = file.write_all(format!("{reply}\n").as_bytes());
            unsafe {
                FlushFileBuffers(pipe);
                DisconnectNamedPipe(pipe);
            }
        }
    });
}

// ---- the plugin ------------------------------------------------------------

fn std_handles() -> [HANDLE; 3] {
    unsafe { [GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32), GetStdHandle(-12i32 as u32)] }
}

fn wait_exit(handle: HANDLE, ms: u32) -> Option<u32> {
    if unsafe { WaitForSingleObject(handle, ms) } == WAIT_TIMEOUT {
        return None;
    }
    let mut code = 0;
    unsafe { GetExitCodeProcess(handle, &mut code) };
    Some(code)
}

fn plugin_console_scenario() -> Vec<Tracked> {
    let me = std::env::current_exe().unwrap().to_string_lossy().to_string();
    let own = std_handles();
    let nul = open_inheritable("NUL", OPEN_EXISTING);
    let spawn = |label: &str, flags: u32, job: HANDLE| -> Option<Started> {
        let result = start(&Start {
            exe: me.clone(),
            command_line: format!("\"{me}\" child {label}"),
            flags,
            std: [nul, own[1], own[2]],
            handle_list: true,
            job,
            env: Vec::new(),
            cwd: None,
        });
        emit(json!({
            "who": "plugin", "ev": "child-start", "label": label, "flags": format!("0x{flags:08X}"),
            "nested_job": job != 0,
            "ok": result.is_ok(), "win32_error": result.as_ref().err(),
            "pid": result.as_ref().ok().map(|s| s.info.dwProcessId),
            "assign_to_nested_job_error": result.as_ref().ok().and_then(|s| s.assign_error),
        }));
        result.ok()
    };
    let (job_a, job_b, job_f) = (make_job(true), make_job(true), make_job(true));
    let a = spawn("A-own-group-nested-job", CREATE_NEW_PROCESS_GROUP, job_a).unwrap();
    let b = spawn("B-own-group-nested-job", CREATE_NEW_PROCESS_GROUP, job_b).unwrap();
    let c = spawn("C-plugins-group-no-job", 0, 0).unwrap();
    let d = spawn("D-breakaway-attempt", CREATE_BREAKAWAY_FROM_JOB, 0);
    std::thread::sleep(Duration::from_millis(1500));
    emit(json!({"who": "plugin", "ev": "plugin-console", "console": console_info()}));

    let sent_at = Instant::now();
    let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, a.info.dwProcessId) };
    emit(json!({"who": "plugin", "ev": "ctrl-break-sent", "to_group": a.info.dwProcessId, "ok": sent != 0,
        "win32_error": if sent != 0 { Value::Null } else { json!(last_error()) }}));
    let exit = wait_exit(a.info.hProcess, 3000);
    emit(json!({"who": "plugin", "ev": "after-ctrl-break", "A_exit_code": exit,
        "A_exited_after_ms": sent_at.elapsed().as_millis() as u64,
        "B_alive": wait_exit(b.info.hProcess, 0).is_none(), "C_alive": wait_exit(c.info.hProcess, 0).is_none()}));
    std::thread::sleep(Duration::from_millis(700));

    let terminated = unsafe { TerminateJobObject(job_b, 31) };
    let b_exit = wait_exit(b.info.hProcess, 3000);
    emit(json!({"who": "plugin", "ev": "nested-job-terminated", "call_ok": terminated != 0, "B_exit_code": b_exit,
        "C_alive": wait_exit(c.info.hProcess, 0).is_none()}));

    let f = spawn("F-own-group-nested-job", CREATE_NEW_PROCESS_GROUP, job_f).unwrap();
    std::thread::sleep(Duration::from_millis(700));
    let mut tracked = vec![
        Tracked { label: "A".into(), pid: a.info.dwProcessId, handle: a.info.hProcess },
        Tracked { label: "B".into(), pid: b.info.dwProcessId, handle: b.info.hProcess },
        Tracked { label: "C".into(), pid: c.info.dwProcessId, handle: c.info.hProcess },
        Tracked { label: "F".into(), pid: f.info.dwProcessId, handle: f.info.hProcess },
    ];
    if let Some(d) = d {
        tracked.push(Tracked { label: "D".into(), pid: d.info.dwProcessId, handle: d.info.hProcess });
    }
    emit(json!({"who": "plugin", "ev": "nested-job-membership",
        "F_in_its_nested_job": in_job(&tracked[3], job_f), "C_in_F_job": in_job(&tracked[2], job_f)}));
    tracked
}

fn tail(path: &str) -> String {
    let bytes = std::fs::read(path).unwrap_or_default();
    let from = bytes.len().saturating_sub(6000);
    String::from_utf8_lossy(&bytes[from..]).to_string()
}

fn poll_once(args: &Args) -> Option<String> {
    let exe = args.get("poll-exe", "");
    if exe.is_empty() {
        return None;
    }
    let output = std::process::Command::new(exe)
        .args(args.all("poll-arg"))
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    Some(format!(
        "exit {}: {}{}",
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).trim(),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

fn plugin_provider_scenario(args: &Args) -> Vec<Tracked> {
    let exe = args.get("exe", "");
    let command_line = args.get("cmd", "");
    let log = args.get("log", "provider");
    let stop = args.get("stop", "break");
    let wait_ms = args.number("wait-ms", 5000);
    let ready_text = args.get("ready-text", "");
    let (out_path, err_path) = (format!("{log}.out.txt"), format!("{log}.err.txt"));
    let out = open_inheritable(&out_path, CREATE_ALWAYS);
    let err = open_inheritable(&err_path, CREATE_ALWAYS);
    let nul = open_inheritable("NUL", OPEN_EXISTING);

    let mut env: Vec<(String, Option<String>)> = Vec::new();
    for pair in args.all("env") {
        if let Some((key, value)) = pair.split_once('=') {
            env.push((key.to_string(), Some(value.to_string())));
        }
    }
    for key in args.all("unset") {
        env.push((key, None));
    }
    if args.has("askpass") {
        let name = format!(r"\\.\pipe\climon2-probe-{}", random_hex());
        let answers = args
            .all("answer")
            .iter()
            .filter_map(|pair| pair.split_once('=').map(|(a, b)| (a.to_string(), b.to_string())))
            .collect();
        askpass_server(name.clone(), answers);
        let me = std::env::current_exe().unwrap().to_string_lossy().to_string();
        env.push(("SSH_ASKPASS".into(), Some(me)));
        env.push(("SSH_ASKPASS_REQUIRE".into(), Some("force".into())));
        env.push(("PROBE_ASKPASS_PIPE".into(), Some(name)));
        env.push(("DISPLAY".into(), None));
    }

    let before_processes: HashSet<u32> = snapshot().iter().map(|p| p.pid).collect();
    let before_windows: HashSet<isize> = visible_windows().iter().map(|w| w.hwnd).collect();
    let job = make_job(true);
    let begun = Instant::now();
    let result = start(&Start {
        exe: exe.clone(),
        command_line: command_line.clone(),
        flags: CREATE_NEW_PROCESS_GROUP,
        std: [nul, out, err],
        handle_list: true,
        job,
        env,
        cwd: None,
    });
    emit(json!({
        "who": "plugin", "ev": "provider-start", "exe": exe, "command_line": command_line,
        "ok": result.is_ok(), "win32_error": result.as_ref().err(),
        "pid": result.as_ref().ok().map(|s| s.info.dwProcessId),
        "assign_to_nested_job_error": result.as_ref().ok().and_then(|s| s.assign_error),
    }));
    let Ok(provider) = result else { return Vec::new() };
    let handle = provider.info.hProcess;

    // Up: the ready text, the wait, or the provider's own exit.
    let mut early_exit = None;
    let mut saw_ready = false;
    while (begun.elapsed().as_millis() as u64) < wait_ms {
        early_exit = wait_exit(handle, 100);
        if early_exit.is_some() {
            break;
        }
        if !ready_text.is_empty() && (tail(&out_path).contains(&ready_text) || tail(&err_path).contains(&ready_text)) {
            saw_ready = true;
            break;
        }
    }
    let all = snapshot();
    let descendants = tree(&all, provider.info.dwProcessId, &before_processes);
    let mut tracked: Vec<Tracked> = vec![Tracked { label: "provider".into(), pid: provider.info.dwProcessId, handle }];
    for process in descendants.iter().skip(1) {
        tracked.push(track(&format!("provider's {}", process.name), process.pid));
    }
    let tree_pids: HashSet<u32> = descendants.iter().map(|p| p.pid).collect();
    emit(json!({
        "who": "plugin", "ev": "provider-up", "waited_ms": begun.elapsed().as_millis() as u64,
        "saw_ready_text": saw_ready, "exited_by_itself_with": early_exit,
        "tree": descendants.iter().map(|p| json!({
            "pid": p.pid, "ppid": p.ppid, "name": p.name, "image": image_path(p.pid),
        })).collect::<Vec<_>>(),
        "in_the_nested_job": tracked.iter()
            .map(|t| json!({"label": t.label, "pid": t.pid, "in_job": in_job(t, job)})).collect::<Vec<_>>(),
        "new_visible_windows": visible_windows().iter()
            .filter(|w| !before_windows.contains(&w.hwnd))
            .map(|w| json!({
                "pid": w.pid, "in_the_tree": tree_pids.contains(&w.pid), "image": image_path(w.pid),
                "class": w.class, "title": w.title,
            })).collect::<Vec<_>>(),
        "poll_before_the_stop": poll_once(args),
    }));

    let stopped = Instant::now();
    match stop.as_str() {
        "break" if early_exit.is_none() => {
            let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, provider.info.dwProcessId) };
            let send_error = last_error();
            let within_3s = wait_exit(handle, 3000);
            let exited_ms = stopped.elapsed().as_millis() as u64;
            let later = if within_3s.is_none() { wait_exit(handle, 12000) } else { within_3s };
            emit(json!({
                "who": "plugin", "ev": "ctrl-break-stop", "sent_ok": sent != 0,
                "win32_error": if sent != 0 { Value::Null } else { json!(send_error) },
                "exited_within_3s": within_3s.is_some(),
                "exit_code": later, "exit_code_hex": later.map(|code| format!("0x{code:08X}")),
                "exited_after_ms": if within_3s.is_some() { json!(exited_ms) }
                    else if later.is_some() { json!(stopped.elapsed().as_millis() as u64) } else { Value::Null },
                "alive_just_after": alive(&tracked),
            }));
        }
        "kill" if early_exit.is_none() => {
            let ok = unsafe { TerminateProcess(handle, 99) };
            emit(json!({"who": "plugin", "ev": "terminate-process", "ok": ok != 0}));
        }
        "wait" if early_exit.is_none() => {
            let code = wait_exit(handle, 30000);
            emit(json!({"who": "plugin", "ev": "waited-for-exit", "exit_code": code,
                "after_ms": begun.elapsed().as_millis() as u64}));
        }
        _ => {}
    }
    // What the provider's side shows afterwards, each time the answer changes.
    if args.has("poll-exe") {
        let total = args.number("poll-ms", 5000);
        let mut last = String::new();
        let mut polls = 0;
        while (stopped.elapsed().as_millis() as u64) < total {
            let asked_at = stopped.elapsed().as_millis() as u64;
            let answer = poll_once(args).unwrap_or_default();
            polls += 1;
            if answer != last {
                emit(json!({"who": "plugin", "ev": "poll-changed", "asked_at_ms_after_stop": asked_at,
                    "answered_at_ms_after_stop": stopped.elapsed().as_millis() as u64, "answer": answer}));
                last = answer;
            }
        }
        emit(json!({"who": "plugin", "ev": "poll-end", "polls": polls, "last": last}));
    }
    let before_job_end = alive(&tracked);
    unsafe { TerminateJobObject(job, 98) };
    std::thread::sleep(Duration::from_millis(500));
    emit(json!({"who": "plugin", "ev": "provider-job-terminated", "alive_before": before_job_end,
        "alive_after": alive(&tracked)}));
    emit(json!({"who": "plugin", "ev": "provider-output", "stdout_tail": tail(&out_path), "stderr_tail": tail(&err_path)}));
    tracked
}

fn plugin(args: &Args) {
    let _ = WHO.set("plugin".to_string());
    let _ = EXIT_ON_BREAK.set(false);
    unsafe { SetConsoleCtrlHandler(Some(on_ctrl), 1) };
    emit(json!({"who": "plugin", "ev": "plugin-started", "pid": unsafe { GetCurrentProcessId() },
        "console": console_info()}));
    let tracked = match args.get("scenario", "console").as_str() {
        "provider" => plugin_provider_scenario(args),
        _ => plugin_console_scenario(),
    };
    let mut pids = vec![json!({"label": "plugin", "pid": unsafe { GetCurrentProcessId() }})];
    pids.extend(tracked.iter().map(|t| json!({"label": t.label, "pid": t.pid})));
    emit(json!({"who": "plugin", "ev": "plugin-ready", "pids": pids}));
    let mut line = String::new();
    let stdin = std::io::stdin();
    loop {
        line.clear();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => {
                emit(json!({"who": "plugin", "ev": "plugin-saw-end-of-file"}));
                break;
            }
            Ok(_) => emit(json!({"who": "plugin", "ev": "plugin-read", "line": line.trim_end()})),
        }
    }
    // Leaves its children running, so that the host's job has something to take.
    std::process::exit(0);
}

// ---- the host --------------------------------------------------------------

struct Relay {
    receiver: mpsc::Receiver<(&'static str, Option<String>)>,
    stdout_closed: bool,
}

impl Relay {
    /// Copies the plugin's lines until `until` returns true, the output ends, or the time is up.
    fn pump(&mut self, total: Duration, until: impl Fn(&Value) -> bool) -> Option<Value> {
        let end = Instant::now() + total;
        while Instant::now() < end && !self.stdout_closed {
            match self.receiver.recv_timeout(Duration::from_millis(50)) {
                Ok(("stdout", Some(line))) => {
                    println!("{line}");
                    if let Ok(value) = serde_json::from_str::<Value>(&line) {
                        if until(&value) {
                            return Some(value);
                        }
                    }
                }
                Ok((stream, Some(line))) => emit(json!({"who": "host", "ev": "plugin-stderr", "stream": stream, "text": line})),
                Ok((stream, None)) => {
                    emit(json!({"who": "host", "ev": "stream-closed", "stream": stream}));
                    if stream == "stdout" {
                        self.stdout_closed = true;
                    }
                }
                Err(_) => {}
            }
        }
        // The output has ended; the wait has not.
        std::thread::sleep(end.saturating_duration_since(Instant::now()));
        None
    }
}

fn host(args: &Args, plugin_args: &[String]) {
    let end = args.get("end", "job");
    let timeout = Duration::from_secs(args.number("timeout", 60));
    let handle_list = !args.has("no-handle-list");
    let me = std::env::current_exe().unwrap().to_string_lossy().to_string();

    let mut self_in_any_job = 0;
    unsafe { IsProcessInJob(GetCurrentProcess(), 0, &mut self_in_any_job) };
    emit(json!({
        "who": "host", "ev": "setup", "label": args.get("label", ""), "host_pid": unsafe { GetCurrentProcessId() },
        "host_in_a_job": self_in_any_job != 0, "end": end, "handle_list": handle_list,
        "plugin_arguments": plugin_args, "user_sid": files::current_user_sid(),
        "host_console": console_info(),
    }));

    // Inheritable handles that are not in the handle list.
    let marker_path = std::env::temp_dir().join(format!("climon2-probe-marker-{}.txt", unsafe { GetCurrentProcessId() }));
    let marker_path = marker_path.to_string_lossy().to_string();
    let marker_file = open_inheritable(&marker_path, CREATE_ALWAYS);
    let sa = inheritable();
    let marker_event = unsafe { CreateEventW(&sa, 1, 0, null()) };

    let (stdin_read, stdin_write) = pipe(false);
    let (stdout_read, stdout_write) = pipe(true);
    let (stderr_read, stderr_write) = pipe(true);
    let job = make_job(true);
    let before_processes: HashSet<u32> = snapshot().iter().map(|p| p.pid).collect();
    let before_windows: HashSet<isize> = visible_windows().iter().map(|w| w.hwnd).collect();

    let mut command_line = format!("\"{me}\" plugin");
    for argument in plugin_args {
        command_line.push_str(&format!(" \"{}\"", argument.replace('"', "\\\"")));
    }
    let started_at = Instant::now();
    let result = start(&Start {
        exe: me.clone(),
        command_line: command_line.clone(),
        flags: CREATE_NO_WINDOW,
        std: [stdin_read, stdout_write, stderr_write],
        handle_list,
        job,
        env: Vec::new(),
        cwd: None,
    });
    emit(json!({
        "who": "host", "ev": "plugin-start", "command_line": command_line, "ok": result.is_ok(),
        "win32_error": result.as_ref().err(), "pid": result.as_ref().ok().map(|s| s.info.dwProcessId),
        "assign_error": result.as_ref().ok().and_then(|s| s.assign_error),
    }));
    let Ok(plugin) = result else { return };
    unsafe {
        CloseHandle(stdin_read);
        CloseHandle(stdout_write);
        CloseHandle(stderr_write);
    }
    let (sender, receiver) = mpsc::channel();
    line_reader("stdout", stdout_read, sender.clone());
    line_reader("stderr", stderr_read, sender);
    let mut relay = Relay { receiver, stdout_closed: false };
    let mut stdin = Some(unsafe { File::from_raw_handle(stdin_write as *mut c_void) });

    let ready = relay.pump(timeout, |value| value["ev"] == "plugin-ready");
    emit(json!({"who": "host", "ev": "plugin-ready-seen", "ok": ready.is_some(),
        "after_ms": started_at.elapsed().as_millis() as u64}));

    let all = snapshot();
    let descendants = tree(&all, plugin.info.dwProcessId, &before_processes);
    let mut tracked =
        vec![Tracked { label: "plugin".into(), pid: plugin.info.dwProcessId, handle: plugin.info.hProcess }];
    if let Some(list) = ready.as_ref().and_then(|value| value["pids"].as_array()) {
        for entry in list {
            let pid = entry["pid"].as_u64().unwrap_or(0) as u32;
            if !tracked.iter().any(|t| t.pid == pid) {
                tracked.push(track(entry["label"].as_str().unwrap_or("?"), pid));
            }
        }
    }
    for process in &descendants {
        if !tracked.iter().any(|t| t.pid == process.pid) {
            tracked.push(track(&format!("descendant {}", process.name), process.pid));
        }
    }
    emit(json!({
        "who": "host", "ev": "tree",
        "tree": descendants.iter().map(|p| json!({
            "pid": p.pid, "ppid": p.ppid, "name": p.name, "image": image_path(p.pid),
        })).collect::<Vec<_>>(),
    }));
    emit(json!({
        "who": "host", "ev": "job-membership",
        "in_the_hosts_job": tracked.iter()
            .map(|t| json!({"label": t.label, "pid": t.pid, "in_job": in_job(t, job)})).collect::<Vec<_>>(),
    }));
    let tree_pids: HashSet<u32> = tracked.iter().map(|t| t.pid).collect();
    emit(json!({
        "who": "host", "ev": "windows",
        "new_visible_windows": visible_windows().iter()
            .filter(|w| !before_windows.contains(&w.hwnd))
            .map(|w| json!({
                "pid": w.pid, "in_the_tree": tree_pids.contains(&w.pid), "image": image_path(w.pid),
                "class": w.class, "title": w.title,
            })).collect::<Vec<_>>(),
        "visible_windows_of_the_tree": visible_windows().iter().filter(|w| tree_pids.contains(&w.pid)).count(),
    }));
    emit(json!({
        "who": "host", "ev": "handles",
        "marker_file": tracked.iter()
            .map(|t| json!({"label": t.label, "pid": t.pid, "result": holds_marker(t, marker_file)})).collect::<Vec<_>>(),
        "marker_event": tracked.iter()
            .map(|t| json!({"label": t.label, "pid": t.pid, "result": holds_marker(t, marker_event)})).collect::<Vec<_>>(),
    }));

    emit(json!({"who": "host", "ev": "before-end", "alive": alive(&tracked)}));
    match end.as_str() {
        "job" => {
            let ok = unsafe { TerminateJobObject(job, 1) };
            relay.pump(Duration::from_secs(1), |_| false);
            emit(json!({"who": "host", "ev": "end", "kind": "the host terminates the job", "call_ok": ok != 0,
                "alive_after_1s": alive(&tracked)}));
        }
        "close" => {
            let ok = unsafe { CloseHandle(job) };
            relay.pump(Duration::from_secs(1), |_| false);
            emit(json!({"who": "host", "ev": "end", "kind": "the host closes its only handle to the job",
                "call_ok": ok != 0, "alive_after_1s": alive(&tracked)}));
        }
        "stop" => {
            let asked = Instant::now();
            let wrote = stdin.as_mut().unwrap().write_all(b"{\"method\":\"stop\"}\n");
            drop(stdin.take());
            relay.pump(Duration::from_secs(5), |value| value["ev"] == "plugin-saw-end-of-file");
            let exit = wait_exit(plugin.info.hProcess, 5000);
            emit(json!({"who": "host", "ev": "end", "kind": "the host sends stop and closes stdin",
                "write_ok": wrote.is_ok(), "plugin_exit_code": exit,
                "plugin_exited_after_ms": asked.elapsed().as_millis() as u64, "alive": alive(&tracked)}));
            unsafe { TerminateJobObject(job, 1) };
            relay.pump(Duration::from_secs(1), |_| false);
            emit(json!({"who": "host", "ev": "end-later", "kind": "then the host terminates the job",
                "alive_after_1s": alive(&tracked)}));
        }
        "hostkill" => {
            emit(json!({"who": "host", "ev": "ready-to-be-killed",
                "pids": tracked.iter().map(|t| json!({"label": t.label, "pid": t.pid})).collect::<Vec<_>>()}));
            loop {
                relay.pump(Duration::from_millis(200), |_| false);
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        _ => {}
    }
    kill_all(&tracked);
    unsafe { CloseHandle(marker_file) };
    let _ = std::fs::remove_file(&marker_path);
    std::thread::sleep(Duration::from_millis(300));
    emit(json!({"who": "host", "ev": "cleanup", "alive": alive(&tracked)}));
}

/// Starts the host, optionally inside an outer job, copies its lines, and for
/// `--end hostkill` ends it with TerminateProcess and reports what is alive.
fn supervise(raw: &[String]) {
    let split = raw.iter().position(|a| a == "--").unwrap_or(raw.len());
    let args = Args::parse(&raw[..split]);
    let outer = args.get("outer-job", "none");
    let me = std::env::current_exe().unwrap().to_string_lossy().to_string();
    let mut command_line = format!("\"{me}\" host");
    for argument in raw {
        command_line.push_str(&format!(" \"{}\"", argument.replace('"', "\\\"")));
    }
    let outer_job = match outer.as_str() {
        "plain" => make_job(false),
        "kill" => make_job(true),
        _ => 0,
    };
    let (read, write) = pipe(true);
    let nul = open_inheritable("NUL", OPEN_EXISTING);
    let mut self_in_any_job = 0;
    unsafe { IsProcessInJob(GetCurrentProcess(), 0, &mut self_in_any_job) };
    let result = start(&Start {
        exe: me.clone(),
        command_line,
        flags: 0,
        std: [nul, write, write],
        handle_list: true,
        job: outer_job,
        env: Vec::new(),
        cwd: None,
    });
    emit(json!({"who": "driver", "ev": "host-start", "outer_job": outer, "driver_in_a_job": self_in_any_job != 0,
        "ok": result.is_ok(), "win32_error": result.as_ref().err(),
        "assign_error": result.as_ref().ok().and_then(|s| s.assign_error),
        "driver_console": console_info()}));
    let Ok(host) = result else { return };
    unsafe { CloseHandle(write) };
    let reader = BufReader::new(unsafe { File::from_raw_handle(read as *mut c_void) });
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
        unsafe { TerminateProcess(host.info.hProcess, 97) };
        wait_exit(host.info.hProcess, 5000);
        std::thread::sleep(Duration::from_secs(1));
        emit(json!({"who": "driver", "ev": "end", "kind": "the host is ended with TerminateProcess",
            "alive_after_1s": alive(&tracked)}));
        kill_all(&tracked);
        std::thread::sleep(Duration::from_millis(300));
        emit(json!({"who": "driver", "ev": "cleanup", "alive": alive(&tracked)}));
        let _ = std::fs::remove_file(
            std::env::temp_dir().join(format!("climon2-probe-marker-{}.txt", host.info.dwProcessId)),
        );
        break;
    }
    wait_exit(host.info.hProcess, 5000);
}

// ---- Credential Manager ----------------------------------------------------

fn cred() {
    let target = wide("climon2-probe-976");
    let mut user = wide("probe");
    let mut blob = *b"probe-secret";
    let mut target_mut = target.clone();
    let credential = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: target_mut.as_mut_ptr(),
        Comment: null_mut(),
        LastWritten: [0, 0],
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: null_mut(),
        TargetAlias: null_mut(),
        UserName: user.as_mut_ptr(),
    };
    let read = |label: &str| {
        let mut found: *mut CREDENTIALW = null_mut();
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) };
        let error = last_error();
        if ok == 0 {
            emit(json!({"ev": "cred", "step": label, "ok": false, "win32_error": error}));
            return;
        }
        let (text, persist) = unsafe {
            let c = &*found;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            (String::from_utf8_lossy(bytes).to_string(), c.Persist)
        };
        unsafe { CredFree(found as *const c_void) };
        emit(json!({"ev": "cred", "step": label, "ok": true, "blob": text, "persist": persist}));
    };
    emit(json!({"ev": "cred-setup", "user_sid": files::current_user_sid(),
        "SESSIONNAME": std::env::var("SESSIONNAME").ok(), "SSH_CONNECTION": std::env::var("SSH_CONNECTION").ok()}));
    let wrote = unsafe { CredWriteW(&credential, 0) };
    let error = last_error();
    emit(json!({"ev": "cred", "step": "write (generic, kept on this computer only)", "ok": wrote != 0,
        "win32_error": if wrote != 0 { Value::Null } else { json!(error) }}));
    read("read");
    let deleted = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
    let error = last_error();
    emit(json!({"ev": "cred", "step": "delete", "ok": deleted != 0,
        "win32_error": if deleted != 0 { Value::Null } else { json!(error) }}));
    read("read after delete");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let known = ["run", "host", "plugin", "child", "cred", "inspect", "pathwalk"];
    if let Ok(pipe_name) = std::env::var("PROBE_ASKPASS_PIPE") {
        if !args.first().is_some_and(|first| known.contains(&first.as_str())) {
            askpass_helper(&pipe_name, &args);
            return;
        }
    }
    match args.first().map(String::as_str) {
        Some("pathwalk") => emit(files::pathwalk(&args[1..])),
        Some("inspect") => {
            let user = files::current_user_sid();
            for path in &args[1..] {
                emit(json!({"ev": "inspect", "result": files::inspect(path, &user)}));
            }
        }
        Some("cred") => cred(),
        Some("run") => supervise(&args[1..]),
        Some("host") => {
            let rest = &args[1..];
            let split = rest.iter().position(|a| a == "--").unwrap_or(rest.len());
            host(&Args::parse(&rest[..split]), rest.get(split + 1..).unwrap_or(&[]));
        }
        Some("plugin") => plugin(&Args::parse(&args[1..])),
        Some("child") => child(args.get(1).map(String::as_str).unwrap_or("child")),
        _ => eprintln!("usage: plugprobe run|cred|inspect|pathwalk ... (see src/main.rs)"),
    }
}
