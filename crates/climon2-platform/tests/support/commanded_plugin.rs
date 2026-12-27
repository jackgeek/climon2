//! A plugin for the Windows tests of the plugin process start: the test
//! program itself, run from a copy named `plugin.exe`. It answers each line
//! of its standard input, a command, with one line, and exits when its input
//! closes. A process it starts is the same program with the argument
//! `child`, and stays until it is ended.
use std::{
    env, fs,
    io::{self, BufRead, Write},
    os::windows::process::CommandExt,
    process::{self, Command, Stdio},
    thread,
};
use windows_sys::Win32::System::{
    Console::{GetConsoleProcessList, GetConsoleWindow},
    Diagnostics::Debug::GetErrorMode,
    Threading::CREATE_BREAKAWAY_FROM_JOB,
};

/// How much `much` writes to each stream: more than a pipe holds, and no
/// whole number of looks.
pub const MUCH: usize = 5 * 32_768 / 2;

/// The C runtime calls every function of this section before `main`, so a
/// program run as `plugin.exe` never comes to the test harness, whose own
/// output and reading of its arguments would be in the way.
#[used]
#[unsafe(link_section = ".CRT$XCU")]
static BEFORE_MAIN: extern "C" fn() = before_main;

extern "C" fn before_main() {
    let program = env::current_exe().unwrap();
    if program.file_stem().is_some_and(|name| name == "plugin") {
        run();
    }
}

pub fn run() -> ! {
    match env::args().nth(1).as_deref() {
        Some("child") => stay(),
        Some("chatty-child") => loop {
            // Its reader is gone once this fails.
            if writeln!(io::stdout(), "chatter").is_err() {
                stay();
            }
        },
        _ => {}
    }
    let mut input = io::stdin().lock();
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).unwrap() == 0 {
            say("closed");
            process::exit(0);
        }
        obey(&line);
    }
}

fn stay() -> ! {
    loop {
        thread::park();
    }
}

fn say(line: &str) {
    let mut output = io::stdout().lock();
    output.write_all(format!("{line}\n").as_bytes()).unwrap();
    output.flush().unwrap();
}

fn obey(line: &str) {
    let command = line.trim_end();
    let (word, rest) = command.split_once(' ').unwrap_or((command, ""));
    match word {
        "echo" => say(&format!("{line:?}")),
        "length" => {
            let sum: u64 = rest.bytes().map(u64::from).sum();
            say(&format!("{} {sum}", rest.len()));
        }
        "number" => say(&process::id().to_string()),
        "arguments" => say(&format!("{:?}", env::args().skip(1).collect::<Vec<_>>())),
        "program" => say(&env::current_exe().unwrap().display().to_string()),
        "folder" => {
            let folder = fs::canonicalize(env::current_dir().unwrap()).unwrap();
            say(&folder.display().to_string());
        }
        "environment" => say(&format!("{:?}", env::vars_os().collect::<Vec<_>>())),
        // The call takes nothing.
        "errors" => say(&unsafe { GetErrorMode() }.to_string()),
        "window" => say(window()),
        "console" => say(&format!("{:?}", console())),
        "child" | "chatty-child" => say(&started(word, 0)),
        "child-away" => say(&started("child", CREATE_BREAKAWAY_FROM_JOB)),
        "complain" => {
            io::stderr().write_all(b"a complaint\n").unwrap();
            say("complained");
        }
        "much" => much(),
        "last-words" => {
            say("last words");
            process::exit(3);
        }
        "deaf" => {
            say("deaf");
            stay();
        }
        other => panic!("no command {other:?}"),
    }
}

fn window() -> &'static str {
    // The call takes nothing.
    let window = unsafe { GetConsoleWindow() };
    if window.is_null() { "none" } else { "one" }
}

/// The numbers of the processes that share this one's console.
fn console() -> Vec<u32> {
    let mut numbers = vec![0; 64];
    // The call writes at most as many numbers as it is told of.
    let count = unsafe { GetConsoleProcessList(numbers.as_mut_ptr(), numbers.len() as u32) };
    numbers.truncate(count as usize);
    numbers
}

/// Starts a process of its own as `role`; its number, or why not. Only a
/// chatty one keeps the standard output.
fn started(role: &str, flags: u32) -> String {
    let output = if role == "chatty-child" {
        Stdio::inherit()
    } else {
        Stdio::null()
    };
    let child = Command::new(env::current_exe().unwrap())
        .arg(role)
        .creation_flags(flags)
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(Stdio::null())
        .spawn();
    match child {
        Ok(child) => child.id().to_string(),
        Err(error) => format!("refused {}", error.raw_os_error().unwrap()),
    }
}

/// Fills both streams at once, and exits.
fn much() {
    let filled = thread::spawn(|| io::stderr().write_all(&vec![b'x'; MUCH]).unwrap());
    let mut output = io::stdout().lock();
    output.write_all(&vec![b'x'; MUCH]).unwrap();
    output.flush().unwrap();
    filled.join().unwrap();
    process::exit(0);
}
