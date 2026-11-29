//! Probe 4: LockFileEx release on exit and on TerminateProcess, and a lock
//! whose handle is handed to a child through a one-entry handle list.

use crate::util::{emit, last_error, now_ms, spawn_with_one_handle, wide, Args};
use serde_json::json;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, LockFileEx, ReadFile, UnlockFileEx, WriteFile, FILE_ATTRIBUTE_NORMAL,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, LOCKFILE_EXCLUSIVE_LOCK,
    LOCKFILE_FAIL_IMMEDIATELY, OPEN_ALWAYS,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, TerminateProcess, WaitForSingleObject, INFINITE,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_SYNCHRONIZE,
};
use windows_sys::Win32::System::IO::OVERLAPPED;

fn open(path: &str) -> HANDLE {
    let w = wide(path);
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        panic!("CreateFileW {path}: {}", last_error());
    }
    h
}

/// Exclusive, fail-immediately lock on the whole file range. Returns the
/// Win32 error, or None on success.
fn lock(h: HANDLE) -> Option<u32> {
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        LockFileEx(h, LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY, 0, u32::MAX, u32::MAX, &mut ov)
    };
    if ok != 0 { None } else { Some(last_error()) }
}

fn unlock(h: HANDLE) -> Option<u32> {
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    let ok = unsafe { UnlockFileEx(h, 0, u32::MAX, u32::MAX, &mut ov) };
    if ok != 0 { None } else { Some(last_error()) }
}

/// Takes the lock and holds it, then ends as `--end` says: `exit` (normal
/// return after `--hold` ms) or `spin` (never ends; for TerminateProcess).
pub fn hold(a: &Args) {
    let path = a.s("path", "probe.lock");
    let h = open(&path);
    let err = lock(h);
    emit(json!({"probe": "lock", "path": path, "lock_err": err}));
    if a.s("end", "exit") == "spin" {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }
    std::thread::sleep(Duration::from_millis(a.n("hold", 1000)));
    emit(json!({"probe": "lock-exit"}));
}

/// Tries the lock once, or, with `--kill-pid` / `--wait-pid`, ends or waits
/// for that process and then retries until the lock is won, timing the gap.
pub fn try_lock(a: &Args) {
    let path = a.s("path", "probe.lock");
    let h = open(&path);
    let mut t0 = now_ms();
    let mut how = "once";
    if let Some(p) = a.get("kill-pid").or_else(|| a.get("wait-pid")) {
        let kill = a.get("kill-pid").is_some();
        how = if kill { "kill" } else { "wait" };
        let ph = unsafe {
            OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, p.parse().unwrap())
        };
        let before = lock(h);
        if before.is_none() {
            // Free before the target ended: this process now holds it, so
            // timing the release would only time this process against itself.
            emit(json!({"probe": "lock-try", "how": how, "path": path, "target_pid": p, "lock_err_before": null, "free_while_target_alive": true}));
            unsafe { if kill { TerminateProcess(ph, 0xDEAD); } CloseHandle(ph); CloseHandle(h) };
            return;
        }
        if kill {
            t0 = now_ms();
            unsafe { TerminateProcess(ph, 0xDEAD) };
        }
        let w = unsafe { WaitForSingleObject(ph, INFINITE) };
        let t_exit = now_ms();
        let mut tries = 0u64;
        let deadline = Instant::now() + Duration::from_millis(a.n("timeout", 10000));
        let mut err = lock(h);
        while err.is_some() && Instant::now() < deadline {
            tries += 1;
            std::thread::sleep(Duration::from_micros(100));
            err = lock(h);
        }
        let t_won = now_ms();
        if !kill {
            t0 = t_exit;
        }
        emit(json!({
            "probe": "lock-try", "how": how, "path": path, "target_pid": p,
            "lock_err_before": before, "wait_ok": w == WAIT_OBJECT_0,
            "ms_kill_to_exit_signal": t_exit - t0,
            "lock_err": err, "retries": tries, "ms_to_lock": t_won - t0,
        }));
        unsafe { CloseHandle(ph) };
    } else {
        let err = lock(h);
        emit(json!({"probe": "lock-try", "how": how, "tag": a.s("tag", ""), "path": path, "lock_err": err}));
    }
    unsafe { CloseHandle(h) };
}

/// The upgrade restart and the launcher: lock, start a child holding only
/// the lock's handle, close this copy, then wait for the child (`--wait`,
/// spawn-and-wait) or exit at once.
pub fn handoff(a: &Args) {
    let path = a.s("path", "probe.lock");
    let h = open(&path);
    let err = lock(h);
    let (ph, child) = spawn_with_one_handle(
        h,
        &["lock-child".into(), "--handle".into(), (h as usize).to_string(), "--hold".into(), a.n("hold", 5000).to_string(), if a.flag("child-unlock") { "--unlock".into() } else { "--keep".into() }, if a.flag("child-relock") { "--relock".into() } else { "--no-relock".into() }],
    );
    let close_ok = if a.flag("keep-parent") { -1 } else { unsafe { CloseHandle(h) } };
    emit(json!({"probe": "lock-handoff", "path": path, "lock_err": err, "child_pid": child, "parent_close_ok": close_ok, "parent_waits": a.flag("wait")}));
    if a.flag("wait") {
        let w = unsafe { WaitForSingleObject(ph, INFINITE) };
        let mut code = 0u32;
        unsafe { GetExitCodeProcess(ph, &mut code) };
        emit(json!({"probe": "lock-handoff-waited", "wait": w == WAIT_OBJECT_0, "child_exit": code}));
    }
    unsafe { CloseHandle(ph) };
}

pub fn child(a: &Args) {
    let h = a.get("handle").unwrap().parse::<usize>().unwrap() as HANDLE;
    // Can the child, which holds the same file object, use the locked range?
    let mut b = [0u8; 1];
    let mut n = 0u32;
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    let w_ok = unsafe { WriteFile(h, b"x".as_ptr(), 1, &mut n, &mut ov) };
    let w_err = if w_ok == 0 { Some(last_error()) } else { None };
    let mut ov2: OVERLAPPED = unsafe { std::mem::zeroed() };
    let r_ok = unsafe { ReadFile(h, b.as_mut_ptr(), 1, &mut n, &mut ov2) };
    let r_err = if r_ok == 0 { Some(last_error()) } else { None };
    // Does the child own the lock? Re-locking from it tells.
    let relock = if a.flag("relock") { lock(h) } else { Some(0) };
    emit(json!({"probe": "lock-child", "handle": h as usize, "write_err": w_err, "read_err": r_err, "relock_err": relock, "relocked": a.flag("relock")}));
    std::thread::sleep(Duration::from_millis(a.n("hold", 5000)));
    if a.flag("unlock") {
        let u = unlock(h);
        emit(json!({"probe": "lock-child-unlock", "unlock_err": u}));
    }
    emit(json!({"probe": "lock-child-exit"}));
}
