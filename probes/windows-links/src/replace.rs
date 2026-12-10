//! Probe 3: MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH) over a file another
//! process holds open, and how long Defender holds a newly written file.

use crate::util::{emit, last_error, now_ms, wide, Args};
use serde_json::json;
use std::os::windows::ffi::OsStrExt;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, MoveFileExW, ReadFile, WriteFile, CREATE_NEW,
    FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_MODE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    OPEN_EXISTING,
};

fn share(s: &str) -> FILE_SHARE_MODE {
    let mut m = 0;
    if s.contains('r') { m |= FILE_SHARE_READ }
    if s.contains('w') { m |= FILE_SHARE_WRITE }
    if s.contains('d') { m |= FILE_SHARE_DELETE }
    m
}

fn open_existing(path: &str, access: u32, sh: FILE_SHARE_MODE) -> Result<HANDLE, u32> {
    let w = wide(path);
    let h = unsafe {
        CreateFileW(w.as_ptr(), access, sh, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, std::ptr::null_mut())
    };
    if h == INVALID_HANDLE_VALUE { Err(last_error()) } else { Ok(h) }
}

/// Opens `--path` for reading with `--share` (any of r, w, d) and holds it
/// for `--hold` ms, reading it again at the end to see which contents it has.
pub fn hold_open(a: &Args) {
    let path = a.s("path", "key");
    let sh = a.s("share", "rwd");
    match open_existing(&path, GENERIC_READ, share(&sh)) {
        Ok(h) => {
            emit(json!({"probe": "hold-open", "path": path, "share": sh, "open_err": null}));
            std::thread::sleep(Duration::from_millis(a.n("hold", 3000)));
            let mut buf = [0u8; 64];
            let mut n = 0u32;
            unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut n, std::ptr::null_mut()) };
            emit(json!({"probe": "hold-open-end", "read": String::from_utf8_lossy(&buf[..n as usize])}));
            unsafe { CloseHandle(h) };
        }
        Err(e) => emit(json!({"probe": "hold-open", "path": path, "share": sh, "open_err": e})),
    }
}

/// Writes `contents` to a new file with CREATE_NEW and flushes it.
fn write_new(path: &str, contents: &[u8]) -> Result<(), u32> {
    let w = wide(path);
    let h = unsafe {
        CreateFileW(w.as_ptr(), GENERIC_WRITE, 0, std::ptr::null(), CREATE_NEW, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT, std::ptr::null_mut())
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(last_error());
    }
    let mut n = 0u32;
    let ok = unsafe { WriteFile(h, contents.as_ptr(), contents.len() as u32, &mut n, std::ptr::null_mut()) };
    let f = unsafe { FlushFileBuffers(h) };
    unsafe { CloseHandle(h) };
    if ok == 0 || f == 0 { Err(last_error()) } else { Ok(()) }
}

/// The alternative to MoveFileExW: open the temporary file with DELETE access
/// and rename it over the target with FileRenameInfoEx and
/// FILE_RENAME_FLAG_REPLACE_IF_EXISTS | FILE_RENAME_FLAG_POSIX_SEMANTICS.
fn posix_replace(from: &str, to: &str) -> Option<u32> {
    use windows_sys::Win32::Storage::FileSystem::{
        FileRenameInfoEx, SetFileInformationByHandle, DELETE, FILE_RENAME_INFO,
    };
    let h = match open_existing(from, DELETE | GENERIC_WRITE, 0) {
        Ok(h) => h,
        Err(e) => return Some(e),
    };
    let name: Vec<u16> = std::ffi::OsStr::new(to).encode_wide().collect();
    let size = std::mem::size_of::<FILE_RENAME_INFO>() + name.len() * 2;
    let mut buf = vec![0u8; size];
    unsafe {
        let info = buf.as_mut_ptr() as *mut FILE_RENAME_INFO;
        (*info).Anonymous.Flags = 0x1 | 0x2; // REPLACE_IF_EXISTS | POSIX_SEMANTICS
        (*info).RootDirectory = std::ptr::null_mut();
        (*info).FileNameLength = (name.len() * 2) as u32;
        std::ptr::copy_nonoverlapping(name.as_ptr(), (*info).FileName.as_mut_ptr(), name.len());
        let ok = SetFileInformationByHandle(h, FileRenameInfoEx, buf.as_ptr() as *const _, size as u32);
        let e = if ok != 0 { None } else { Some(last_error()) };
        CloseHandle(h);
        e
    }
}

fn move_replace(from: &str, to: &str, wt: bool) -> Option<u32> {
    if std::env::var("PROBE_POSIX_RENAME").is_ok() {
        return posix_replace(from, to);
    }
    let (f, t) = (wide(from), wide(to));
    let mut flags = MOVEFILE_REPLACE_EXISTING;
    if wt { flags |= MOVEFILE_WRITE_THROUGH }
    let ok = unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), flags) };
    if ok != 0 { None } else { Some(last_error()) }
}

/// One key-file replace: temp file beside `--path`, flushed, moved over it.
/// With `--retry-ms`, a failed move is retried every 10 ms until then.
pub fn replace(a: &Args) {
    let path = a.s("path", "key");
    let tmp = format!("{path}.{}.tmp", std::process::id());
    let contents = a.s("contents", "new");
    let wt = !a.flag("no-wt");
    let t0 = Instant::now();
    let w = write_new(&tmp, contents.as_bytes());
    let mut err = move_replace(&tmp, &path, wt);
    let retry = Duration::from_millis(a.n("retry-ms", 0));
    let mut tries = 0;
    while err.is_some() && t0.elapsed() < retry {
        std::thread::sleep(Duration::from_millis(10));
        tries += 1;
        err = move_replace(&tmp, &path, wt);
    }
    let tmp_left = std::path::Path::new(&tmp).exists();
    if err.is_some() {
        let _ = std::fs::remove_file(&tmp);
    }
    let now = std::fs::read_to_string(&path).unwrap_or_default();
    emit(json!({
        "probe": "replace", "tag": a.s("tag", ""), "path": path, "write_through": wt, "posix_rename": std::env::var("PROBE_POSIX_RENAME").is_ok(),
        "write_err": w.err(), "move_err": err, "retries": tries,
        "ms": t0.elapsed().as_secs_f64() * 1000.0, "tmp_left_after_move": tmp_left,
        "contents_now": now,
    }));
}

/// Defender hold: `--n` times, write a fresh file in `--dir` and at once try
/// to open it with no sharing and to replace it, retrying every 0.5 ms;
/// records how long each was refused. `--kind key` writes key-like text,
/// `--kind pe` copies `--pe` (an executable) to provoke a full scan.
pub fn defender(a: &Args) {
    let dir = a.s("dir", ".");
    let n = a.n("n", 100);
    let kind = a.s("kind", "key");
    let pe = a.get("pe").map(|p| std::fs::read(p).unwrap());
    let mut worst = 0f64;
    let mut held = 0u64;
    for i in 0..n {
        let target = format!("{dir}\\fresh-{}-{i}", std::process::id());
        let contents: Vec<u8> = match (&kind[..], &pe) {
            ("pe", Some(b)) => b.clone(),
            _ => format!("climon2-link-key v1\n{:064x}\n", (now_ms() as u128) * 2654435761u128 + i as u128).into_bytes(),
        };
        write_new(&target, &contents).expect("write");
        let t0 = now_ms();
        // Exclusive open: fails while any other handle (a scanner's) is open.
        let mut excl_tries = 0u64;
        let mut last = None;
        let excl_ms = loop {
            match open_existing(&target, GENERIC_READ | GENERIC_WRITE, 0) {
                Ok(h) => {
                    unsafe { CloseHandle(h) };
                    break now_ms() - t0;
                }
                Err(e) => {
                    last = Some(e);
                    excl_tries += 1;
                    if now_ms() - t0 > 5000.0 { break -1.0 }
                    std::thread::sleep(Duration::from_micros(500));
                }
            }
        };
        // Then a replace over the fresh file from another fresh file.
        let tmp = format!("{target}.tmp");
        write_new(&tmp, &contents).expect("write tmp");
        let t1 = now_ms();
        let mut mv_tries = 0u64;
        let mut mv_last = None;
        let mv_ms = loop {
            match move_replace(&tmp, &target, true) {
                None => break now_ms() - t1,
                Some(e) => {
                    mv_last = Some(e);
                    mv_tries += 1;
                    if now_ms() - t1 > 5000.0 { break -1.0 }
                    std::thread::sleep(Duration::from_micros(500));
                }
            }
        };
        if excl_tries > 0 || mv_tries > 0 { held += 1 }
        worst = worst.max(excl_ms).max(mv_ms);
        emit(json!({
            "probe": "defender", "kind": kind, "i": i, "bytes": contents.len(),
            "excl_open_ms": excl_ms, "excl_refusals": excl_tries, "excl_last_err": last,
            "replace_ms": mv_ms, "replace_refusals": mv_tries, "replace_last_err": mv_last,
        }));
        let _ = std::fs::remove_file(&target);
        let _ = std::fs::remove_file(&tmp);
    }
    emit(json!({"probe": "defender-summary", "kind": kind, "n": n, "held": held, "worst_ms": worst}));
}
