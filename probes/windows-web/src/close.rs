//! Probe 3: what a closing console leaves the web monitor to close its web
//! views. `views-serve` stands for the web monitor and holds `--views`
//! loopback connections; `views-client`, started outside the console, stands
//! for the browsers and logs what each connection receives and how it ends.
//!
//! When the console control handler runs, the server writes a WebSocket Close
//! frame with code 4002 to every connection, shuts its sending side, and then
//! does what `--mode` says:
//! - `return`: returns from the handler, which lets Windows end the process;
//! - `exit`: ends the process itself with status 129;
//! - `linger`: never returns, and logs a heartbeat until Windows ends it.
//!
//! `--chain N` puts N waiting processes above the server in the same console,
//! each started by the one before, as the launcher starts the CLI and the CLI
//! the web monitor, and as each upgrade restart leaves one more old web
//! monitor waiting for the new one. A waiting process ignores the event,
//! waits for its child and ends with the child's status.

use crate::util::{emit, now_ms, this_exe, Args};
use serde_json::json;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use windows_sys::core::BOOL;
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
use windows_sys::Win32::System::Threading::ExitProcess;

/// A WebSocket Close frame from a server, with status 4002.
const CLOSE_4002: [u8; 4] = [0x88, 0x02, 0x0f, 0xa2];

struct Server {
    tag: String,
    mode: String,
    views: Vec<TcpStream>,
}

static TAG: OnceLock<String> = OnceLock::new();
static SERVER: Mutex<Option<Server>> = Mutex::new(None);
static EVENT_AT: Mutex<Option<f64>> = Mutex::new(None);

fn event_name(ev: u32) -> &'static str {
    match ev {
        0 => "CTRL_C",
        1 => "CTRL_BREAK",
        2 => "CTRL_CLOSE",
        5 => "CTRL_LOGOFF",
        6 => "CTRL_SHUTDOWN",
        _ => "other",
    }
}

fn forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

/// A waiting process: the event is logged and nothing else happens. Its main
/// thread ends it when its child ends.
unsafe extern "system" fn waiter_handler(ev: u32) -> BOOL {
    emit(
        json!({"probe": "views-event", "role": "waiter", "tag": TAG.get(), "event": event_name(ev), "code": ev}),
    );
    forever()
}

unsafe extern "system" fn server_handler(ev: u32) -> BOOL {
    let t0 = now_ms();
    *EVENT_AT.lock().unwrap() = Some(t0);
    let server = SERVER.lock().unwrap().take();
    let Some(mut server) = server else {
        // A second event, or one before the server was ready.
        forever()
    };
    emit(
        json!({"probe": "views-event", "role": "server", "tag": server.tag, "event": event_name(ev), "code": ev}),
    );
    let mut errors = Vec::new();
    for (i, view) in server.views.iter_mut().enumerate() {
        let sent = view
            .write_all(&CLOSE_4002)
            .and_then(|()| view.shutdown(Shutdown::Write));
        if let Err(e) = sent {
            errors.push(json!({"view": i, "err": e.raw_os_error()}));
        }
    }
    emit(json!({
        "probe": "views-closed", "tag": server.tag, "views": server.views.len(),
        "errors": errors, "ms_since_event": now_ms() - t0, "mode": server.mode,
    }));
    match server.mode.as_str() {
        "return" => 1,
        "exit" => ExitProcess(129),
        _ => {
            // Keep the connections open, as a handler that never finishes would.
            std::mem::forget(server);
            forever()
        }
    }
}

pub fn serve(a: &Args) {
    let tag = a.s("tag", "web");
    let chain = a.n("chain", 0);
    TAG.set(tag.clone()).unwrap();
    if chain > 0 {
        return wait_for_child(a, &tag, chain);
    }
    let views = a.n("views", 16) as usize;
    let port = a.n("port", 47500);
    let listener = TcpListener::bind(("127.0.0.1", port as u16)).expect("bind");
    unsafe { SetConsoleCtrlHandler(Some(server_handler), 1) };
    emit(json!({"probe": "views-listening", "tag": tag, "port": port, "views": views}));
    let mut accepted = Vec::new();
    while accepted.len() < views {
        accepted.push(listener.accept().expect("accept").0);
    }
    *SERVER.lock().unwrap() = Some(Server {
        tag: tag.clone(),
        mode: a.s("mode", "return"),
        views: accepted,
    });
    emit(json!({"probe": "views-ready", "tag": tag, "views": views}));
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let since = EVENT_AT.lock().unwrap().map(|t| now_ms() - t);
        if let Some(ms) = since {
            emit(json!({"probe": "views-beat", "tag": tag, "ms_since_event": ms}));
        }
    }
}

/// Starts the next process of the chain in this console and ends with its
/// status, as every Windows hand-off does.
fn wait_for_child(a: &Args, tag: &str, chain: u64) {
    unsafe { SetConsoleCtrlHandler(Some(waiter_handler), 1) };
    let mut args = vec![
        "views-serve".to_owned(),
        "--tag".into(),
        format!("{tag}>c{chain}"),
        "--chain".into(),
        (chain - 1).to_string(),
    ];
    for key in ["views", "port", "mode"] {
        if let Some(value) = a.get(key) {
            args.extend([format!("--{key}"), value]);
        }
    }
    let mut child = this_exe(&args).spawn().expect("spawn the next process");
    emit(json!({"probe": "views-waiting", "tag": tag, "child": child.id()}));
    let status = child.wait().expect("wait");
    let code = status.code().unwrap_or(-1);
    emit(json!({"probe": "views-child-ended", "tag": tag, "child_status": code as u32}));
    unsafe { ExitProcess(code as u32) }
}

/// The browsers: `--views` connections to the server, each read to its end.
pub fn client(a: &Args) {
    let views = a.n("views", 16);
    let port = a.n("port", 47500) as u16;
    let tag = a.s("tag", "");
    let handles: Vec<_> = (0..views)
        .map(|i| {
            let tag = tag.clone();
            std::thread::spawn(move || {
                let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
                emit(json!({"probe": "view-open", "tag": tag, "view": i}));
                let mut received = Vec::new();
                let mut buf = [0u8; 64];
                let end = loop {
                    match stream.read(&mut buf) {
                        Ok(0) => break json!("closed in order"),
                        Ok(n) => {
                            received.extend_from_slice(&buf[..n]);
                            emit(json!({"probe": "view-bytes", "tag": tag, "view": i, "bytes": n}));
                        }
                        Err(e) => break json!({"err": e.raw_os_error()}),
                    }
                };
                emit(json!({
                    "probe": "view-end", "tag": tag, "view": i, "end": end,
                    "close_frame_received": received == CLOSE_4002,
                    "received": received.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                }));
            })
        })
        .collect();
    for handle in handles {
        handle.join().ok();
    }
}
