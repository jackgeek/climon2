//! Argument parsing, JSON output and the wall clock.

use serde_json::{json, Value};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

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
    /// Every value given for a repeated option, in order.
    #[cfg(feature = "https")]
    pub fn all(&self, k: &str) -> Vec<String> {
        let key = format!("--{k}");
        self.0
            .windows(2)
            .filter(|pair| pair[0] == key)
            .map(|pair| pair[1].clone())
            .collect()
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
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1000.0
}

/// The account the process runs as. On Windows this is `GetUserNameW`, not
/// `%USERNAME%`, which a process started with other credentials can inherit
/// from its parent.
#[cfg(windows)]
pub fn token_user() -> String {
    let mut buf = [0u16; 257];
    let mut n = buf.len() as u32;
    let ok = unsafe {
        windows_sys::Win32::System::WindowsProgramming::GetUserNameW(buf.as_mut_ptr(), &mut n)
    };
    if ok == 0 {
        return format!("error {}", std::io::Error::last_os_error());
    }
    String::from_utf16_lossy(&buf[..n as usize - 1])
}

#[cfg(not(windows))]
pub fn token_user() -> String {
    std::env::var("USER").unwrap_or_default()
}

/// Writes one JSON line, adding the wall clock, the pid and the user.
pub fn emit(mut v: Value) {
    if let Value::Object(m) = &mut v {
        m.insert("t_ms".into(), json!(now_ms()));
        m.insert("pid".into(), json!(std::process::id()));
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

/// `this exe [--out <file>] <args>`, for a helper process a probe starts.
#[cfg(windows)]
pub fn this_exe(args: &[String]) -> std::process::Command {
    let mut c = std::process::Command::new(std::env::current_exe().unwrap());
    if let Ok(o) = std::env::var("PROBE_OUT") {
        c.args(["--out", &o]);
    }
    c.args(args);
    c
}
