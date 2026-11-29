//! Probe 5 helper: host a close-watch chain in a pseudoconsole, inbox
//! (kernel32's CreatePseudoConsole) or bundled (`--conpty <conpty.dll>`,
//! which starts the OpenConsole.exe beside it), then close the
//! pseudoconsole after `--after` ms while draining its output.

use crate::util::{emit, last_error, now_ms, wide, Args};
use serde_json::json;
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Storage::FileSystem::ReadFile;
use windows_sys::Win32::System::Console::{COORD, HPCON};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, InitializeProcThreadAttributeList, UpdateProcThreadAttribute,
    EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

type CreateFn = unsafe extern "system" fn(COORD, HANDLE, HANDLE, u32, *mut HPCON) -> i32;
type CloseFn = unsafe extern "system" fn(HPCON);

pub fn host(a: &Args) {
    let (create, close): (CreateFn, CloseFn) = match a.get("conpty") {
        Some(dll) => unsafe {
            let m = LoadLibraryExW(wide(&dll).as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
            if m.is_null() { panic!("load {dll}: {}", last_error()) }
            (
                std::mem::transmute(GetProcAddress(m, c"ConptyCreatePseudoConsole".as_ptr() as _).expect("create")),
                std::mem::transmute(GetProcAddress(m, c"ConptyClosePseudoConsole".as_ptr() as _).expect("close")),
            )
        },
        None => (
            windows_sys::Win32::System::Console::CreatePseudoConsole as CreateFn,
            windows_sys::Win32::System::Console::ClosePseudoConsole as CloseFn,
        ),
    };
    unsafe {
        let (mut in_r, mut in_w, mut out_r, mut out_w) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        CreatePipe(&mut in_r, &mut in_w, std::ptr::null(), 0);
        CreatePipe(&mut out_r, &mut out_w, std::ptr::null(), 0);
        let mut pc: HPCON = 0;
        let hr = create(COORD { X: 120, Y: 30 }, in_r, out_w, 0, &mut pc);
        if hr != 0 { panic!("create pseudoconsole: {hr:#x}") }
        CloseHandle(in_r);
        CloseHandle(out_w);
        // Drain output so the pseudoconsole never blocks on a full pipe.
        let out_r_v = out_r as usize;
        std::thread::spawn(move || {
            let mut b = [0u8; 4096];
            let mut n = 0u32;
            while ReadFile(out_r_v as HANDLE, b.as_mut_ptr(), b.len() as u32, &mut n, std::ptr::null_mut()) != 0 && n > 0 {}
        });
        let mut size = 0usize;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
        let mut buf = vec![0u8; size];
        let list = buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
        InitializeProcThreadAttributeList(list, 1, 0, &mut size);
        UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize, pc as *const _, std::mem::size_of::<HPCON>(), std::ptr::null_mut(), std::ptr::null());
        let exe = std::env::current_exe().unwrap();
        let mut cmdline = format!("\"{}\"", exe.display());
        if let Ok(o) = std::env::var("PROBE_OUT") { cmdline.push_str(&format!(" --out \"{o}\"")) }
        cmdline.push_str(&format!(" close-watch --tag {} --chain {}", a.s("tag", "pty"), a.n("chain", 2)));
        let mut cmd = wide(&cmdline);
        let mut si: STARTUPINFOEXW = std::mem::zeroed();
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES; // null std handles (#300, surprise 2)
        si.lpAttributeList = list;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessW(std::ptr::null(), cmd.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, EXTENDED_STARTUPINFO_PRESENT, std::ptr::null(), std::ptr::null(), &si.StartupInfo, &mut pi) == 0 {
            panic!("CreateProcessW: {}", last_error());
        }
        emit(json!({"probe": "pty-host", "conpty": a.get("conpty"), "leader_pid": pi.dwProcessId}));
        std::thread::sleep(Duration::from_millis(a.n("after", 2000)));
        let t0 = now_ms();
        emit(json!({"probe": "pty-close-begin"}));
        CloseHandle(in_w);
        close(pc);
        emit(json!({"probe": "pty-close-returned", "ms": now_ms() - t0}));
        std::thread::sleep(Duration::from_millis(a.n("linger", 15000)));
    }
}
