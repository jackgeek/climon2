//! Probe 6: the outbound HTTPS client of ADR 0024, on Windows. It asks each
//! `--url` for its root page with the settings the web monitor will use:
//! HTTPS only, no redirect followed, no proxy, and the certificate authorities
//! of Mozilla's list compiled in (`webpki-roots`). A reply with any HTTP
//! status means the certificate was accepted. On Windows it then lists the
//! libraries the process has loaded, to show whether Windows' own certificate
//! code (`crypt32.dll` and its neighbours) took part.

use crate::util::{emit, Args};
use serde_json::{json, Value};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

pub fn run(a: &Args) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .proxy(None)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_millis(a.n("timeout", 10000))))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(RootCerts::WebPki)
                .build(),
        )
        .build()
        .into();
    for url in a.all("url") {
        let (status, error) = match agent.get(&url).call() {
            Ok(response) => (Some(response.status().as_u16()), None),
            Err(error) => (None, Some(error.to_string())),
        };
        emit(json!({
            "probe": "roots", "url": url, "certificate_accepted": status.is_some(),
            "status": status, "error": error,
        }));
    }
    emit(json!({"probe": "roots-modules", "modules": modules()}));
}

/// The base name of every library loaded into this process.
#[cfg(windows)]
fn modules() -> Value {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, MODULEENTRY32W, TH32CS_SNAPMODULE,
    };
    let mut names = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Value::Null;
        }
        let mut entry: MODULEENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
        let mut more = Module32FirstW(snapshot, &mut entry) != 0;
        while more {
            let end = entry
                .szModule
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szModule.len());
            names.push(String::from_utf16_lossy(&entry.szModule[..end]).to_lowercase());
            more = Module32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    names.sort();
    json!(names)
}

#[cfg(not(windows))]
fn modules() -> Value {
    Value::Null
}
