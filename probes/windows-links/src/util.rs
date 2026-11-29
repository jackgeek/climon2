//! Argument parsing, JSON output, clocks and the one-entry handle-list spawn.

use serde_json::{json, Value};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcessId,
    InitializeProcThreadAttributeList, UpdateProcThreadAttribute, EXTENDED_STARTUPINFO_PRESENT,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    STARTUPINFOEXW,
};

pub struct Args(Vec<String>);

impl Args {
    pub fn new(v: &[String]) -> Self {
        Args(v.to_vec())
    }
    pub fn get(&self, k: &str) -> Option<String> {
        let key = format!("--{k}");
        self.0
            .iter()
            .position(|s| *s == key)
            .and_then(|i| self.0.get(i + 1).cloned())
    }
    pub fn s(&self, k: &str, d: &str) -> String {
        self.get(k).unwrap_or_else(|| d.to_string())
    }
    pub fn n(&self, k: &str, d: u64) -> u64 {
        self.get(k).map(|v| v.parse().expect(k)).unwrap_or(d)
    }
    pub fn flag(&self, k: &str) -> bool {
        self.0.iter().any(|s| *s == format!("--{k}"))
    }
}

pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0
}

/// The account the process runs as (GetUserNameW), not %USERNAME%, which a
/// process started with other credentials can inherit from its parent.
pub fn token_user() -> String {
    let mut buf = [0u16; 257];
    let mut n = buf.len() as u32;
    let ok = unsafe { windows_sys::Win32::System::WindowsProgramming::GetUserNameW(buf.as_mut_ptr(), &mut n) };
    if ok == 0 { return format!("error {}", last_error()) }
    String::from_utf16_lossy(&buf[..n as usize - 1])
}

pub fn pid() -> u32 {
    unsafe { GetCurrentProcessId() }
}

pub fn last_error() -> u32 {
    unsafe { GetLastError() }
}

/// Writes one JSON line, adding the wall clock, the pid and the user.
pub fn emit(mut v: Value) {
    if let Value::Object(m) = &mut v {
        m.insert("t_ms".into(), json!(now_ms()));
        m.insert("pid".into(), json!(pid()));
        m.insert("user".into(), json!(token_user()));
    }
    let line = format!("{v}\n");
    match std::env::var("PROBE_OUT") {
        Ok(p) => {
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .expect("open --out");
            f.write_all(line.as_bytes()).unwrap();
        }
        Err(_) => {
            print!("{line}");
            std::io::stdout().flush().ok();
        }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Starts `this exe <args>` with `bInheritHandles = TRUE` and a
/// `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` naming only `handle`, which is made
/// inheritable first. Returns the child's process handle and pid.
pub fn spawn_with_one_handle(handle: HANDLE, args: &[String]) -> (HANDLE, u32) {
    unsafe {
        if SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) == 0 {
            panic!("SetHandleInformation: {}", last_error());
        }
        let mut size = 0usize;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
        let mut buf = vec![0u8; size];
        let list = buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
        if InitializeProcThreadAttributeList(list, 1, 0, &mut size) == 0 {
            panic!("InitializeProcThreadAttributeList: {}", last_error());
        }
        let handles = [handle];
        if UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_ptr() as *const _,
            std::mem::size_of_val(&handles),
            std::ptr::null_mut(),
            std::ptr::null(),
        ) == 0
        {
            panic!("UpdateProcThreadAttribute: {}", last_error());
        }
        let exe = std::env::current_exe().unwrap();
        let mut cmdline = format!("\"{}\"", exe.display());
        if let Ok(out) = std::env::var("PROBE_OUT") {
            cmdline.push_str(&format!(" --out \"{out}\""));
        }
        for a in args {
            cmdline.push_str(&format!(" \"{a}\""));
        }
        let mut cmd = wide(&cmdline);
        let mut si: STARTUPINFOEXW = std::mem::zeroed();
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.lpAttributeList = list;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = CreateProcessW(
            std::ptr::null(),
            cmd.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT,
            std::ptr::null(),
            std::ptr::null(),
            &si.StartupInfo,
            &mut pi,
        );
        if ok == 0 {
            panic!("CreateProcessW: {}", last_error());
        }
        DeleteProcThreadAttributeList(list);
        CloseHandle(pi.hThread);
        (pi.hProcess, pi.dwProcessId)
    }
}
