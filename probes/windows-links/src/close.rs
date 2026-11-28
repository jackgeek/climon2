//! Probe 5: how long a console process keeps running after a close, logoff
//! or shutdown event. The handler logs the event and never returns; a
//! heartbeat logs every 50 ms, so the last heartbeat is when Windows ended it.
//! `--chain N` starts N further copies in the same console, each the child
//! of the one before, as the launcher starts the CLI and the CLI the relay.

use crate::util::{emit, now_ms, Args};
use serde_json::json;
use std::sync::OnceLock;
use std::time::Duration;
use windows_sys::core::BOOL;
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

static TAG: OnceLock<String> = OnceLock::new();
static EVENT_AT: std::sync::Mutex<Option<f64>> = std::sync::Mutex::new(None);

unsafe extern "system" fn handler(ev: u32) -> BOOL {
    let t = now_ms();
    *EVENT_AT.lock().unwrap() = Some(t);
    let name = match ev {
        0 => "CTRL_C", 1 => "CTRL_BREAK", 2 => "CTRL_CLOSE", 5 => "CTRL_LOGOFF", 6 => "CTRL_SHUTDOWN",
        _ => "other",
    };
    emit(json!({"probe": "close-event", "tag": TAG.get(), "event": name, "code": ev}));
    // Never return: returning from a close event lets Windows end us at once.
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

pub fn watch(a: &Args) {
    let tag = a.s("tag", "p0");
    TAG.set(tag.clone()).unwrap();
    unsafe { SetConsoleCtrlHandler(Some(handler), 1) };
    let chain = a.n("chain", 0);
    let mut child = None;
    if chain > 0 {
        let exe = std::env::current_exe().unwrap();
        let mut c = std::process::Command::new(exe);
        if let Ok(o) = std::env::var("PROBE_OUT") {
            c.args(["--out", &o]);
        }
        c.args(["close-watch", "--tag", &format!("{tag}>c{chain}"), "--chain", &(chain - 1).to_string()]);
        child = Some(c.spawn().expect("spawn chain"));
    }
    emit(json!({"probe": "close-start", "tag": tag, "child": child.as_ref().map(|c| c.id())}));
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let since = EVENT_AT.lock().unwrap().map(|t| now_ms() - t);
        if let Some(s) = since {
            emit(json!({"probe": "close-beat", "tag": tag, "ms_since_event": s}));
        }
    }
}
