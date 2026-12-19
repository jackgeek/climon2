//! Probe 5: does the pairing QR code draw in a Windows console so that a
//! camera reads it? `qr` draws one in the console it runs in, in one of four
//! ways, and on Windows reads the console's cells back. `qr-decode` reads a
//! screenshot of that console and says whether the code in it decodes: as it
//! is drawn, or only with dark and light exchanged.
//!
//! The four ways:
//! - `half`: the `qrcode` crate's own half-block drawing (ADR 0024). A dark
//!   module is the console's text colour, a light one its background.
//! - `half-swapped`: the same characters with dark and light exchanged, so a
//!   dark module is the console's background.
//! - `sgr`: `half` with black text on a white background set on every line,
//!   so the console's own colours do not matter.
//! - `cells`: two spaces for each module, coloured by background alone. It
//!   needs no block character, and is twice as tall and wide.

use crate::util::{emit, Args};
use qrcode::render::unicode::Dense1x2;
use qrcode::{Color, QrCode};
use serde_json::{json, Value};
use std::time::Duration;

/// A stand-in for a pairing link: about as long as a real one, and naming
/// nothing real.
const PAYLOAD: &str = "https://climon2-example-7280.euw.devtunnels.ms/#pair=ABCD2345";

const BLACK_ON_WHITE: &str = "\x1b[30;47m";
const RESET: &str = "\x1b[0m";

/// The lines to write for `variant`, each without its line ending.
fn render(variant: &str, payload: &str) -> Vec<String> {
    let code = QrCode::new(payload.as_bytes()).expect("QR code");
    let half = |dark: Dense1x2, light: Dense1x2| -> Vec<String> {
        code.render::<Dense1x2>()
            .dark_color(dark)
            .light_color(light)
            .quiet_zone(true)
            .build()
            .lines()
            .map(str::to_owned)
            .collect()
    };
    match variant {
        "half" => half(Dense1x2::Dark, Dense1x2::Light),
        "half-swapped" => half(Dense1x2::Light, Dense1x2::Dark),
        "sgr" => half(Dense1x2::Dark, Dense1x2::Light)
            .into_iter()
            .map(|line| format!("{BLACK_ON_WHITE}{line}{RESET}"))
            .collect(),
        "cells" => cells(&code),
        other => panic!("unknown --variant {other:?}: half, half-swapped, sgr or cells"),
    }
}

/// One line for each row of modules, with a quiet zone of four modules.
fn cells(code: &QrCode) -> Vec<String> {
    const QUIET: usize = 4;
    let width = code.width();
    let colors = code.to_colors();
    let side = width + 2 * QUIET;
    (0..side)
        .map(|y| {
            let mut line = String::new();
            for x in 0..side {
                let inside =
                    (QUIET..QUIET + width).contains(&x) && (QUIET..QUIET + width).contains(&y);
                let dark = inside && colors[(y - QUIET) * width + (x - QUIET)] == Color::Dark;
                line.push_str(if dark { "\x1b[40m  " } else { "\x1b[47m  " });
            }
            line.push_str(RESET);
            line
        })
        .collect()
}

/// `line` as the console's cells hold it: the characters without the colour
/// sequences.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn draw(a: &Args) {
    let variant = a.s("variant", "half");
    let payload = a.s("payload", PAYLOAD);
    let raw = a.flag("raw");
    let lines = render(&variant, &payload);
    let console = console::write(&lines, raw);
    println!("{variant}{}: {payload}", if raw { " (raw)" } else { "" });
    emit(json!({
        "probe": "qr-drawn", "variant": variant, "raw": raw, "payload": payload,
        "lines": lines.len(), "columns": plain(&lines[0]).chars().count(), "console": console,
    }));
    std::thread::sleep(Duration::from_millis(a.n("hold", 0)));
}

/// Every QR code `rqrr` finds and decodes in a greyscale image.
fn decode_luma(width: usize, height: usize, luma: impl Fn(usize, usize) -> u8) -> Vec<String> {
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, luma);
    image
        .detect_grids()
        .iter()
        .filter_map(|grid| grid.decode().ok())
        .map(|(_, text)| text)
        .collect()
}

pub fn decode(a: &Args) {
    let path = a.get("png").expect("--png");
    let expect = a.s("expect", PAYLOAD);
    let image = image::open(&path).expect("open --png").to_luma8();
    let (w, h) = (image.width() as usize, image.height() as usize);
    let at = |x: usize, y: usize| image.get_pixel(x as u32, y as u32).0[0];
    let as_drawn = decode_luma(w, h, at);
    let exchanged = decode_luma(w, h, |x, y| 255 - at(x, y));
    emit(json!({
        "probe": "qr-decode", "tag": a.s("tag", ""), "png": path, "width": w, "height": h,
        "expect": expect,
        "as_drawn": as_drawn, "reads_as_drawn": as_drawn.contains(&expect),
        "exchanged": exchanged, "reads_exchanged": exchanged.contains(&expect),
    }));
}

#[cfg(not(windows))]
mod console {
    use super::Value;

    pub fn write(lines: &[String], _raw: bool) -> Value {
        for line in lines {
            println!("{line}");
        }
        Value::Null
    }
}

/// The Windows console: its modes, code page and font, the write itself, and
/// what its cells hold afterwards.
#[cfg(windows)]
mod console {
    use super::{json, plain, Value};
    use std::io::Write;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetConsoleOutputCP, GetConsoleScreenBufferInfo, GetCurrentConsoleFontEx,
        GetStdHandle, ReadConsoleOutputCharacterW, SetConsoleMode, SetConsoleOutputCP,
        CONSOLE_FONT_INFOEX, CONSOLE_SCREEN_BUFFER_INFO, COORD, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        STD_OUTPUT_HANDLE,
    };

    const UTF8: u32 = 65001;

    /// Writes the lines, by std (`WriteConsoleW`) or, when `raw`, as UTF-8
    /// bytes with `WriteFile` under code page 65001, as climon2's client
    /// writes (ADR 0003, "Client console").
    pub fn write(lines: &[String], raw: bool) -> Value {
        unsafe {
            let out = GetStdHandle(STD_OUTPUT_HANDLE);
            let mut mode = 0u32;
            let is_console = GetConsoleMode(out, &mut mode) != 0;
            let vt_set =
                is_console && SetConsoleMode(out, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0;
            let code_page = GetConsoleOutputCP();
            if raw {
                SetConsoleOutputCP(UTF8);
                for line in lines {
                    let bytes = format!("{line}\r\n").into_bytes();
                    let mut written = 0u32;
                    WriteFile(
                        out,
                        bytes.as_ptr(),
                        bytes.len() as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    );
                }
                SetConsoleOutputCP(code_page);
            } else {
                for line in lines {
                    println!("{line}");
                }
                std::io::stdout().flush().ok();
            }
            let report = json!({
                "is_console": is_console, "mode_before": mode, "vt_set": vt_set,
                "code_page": code_page, "font": font(out), "cells": read_back(out, lines),
            });
            if is_console {
                SetConsoleMode(out, mode);
            }
            report
        }
    }

    unsafe fn font(out: HANDLE) -> Value {
        let mut info: CONSOLE_FONT_INFOEX = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<CONSOLE_FONT_INFOEX>() as u32;
        if GetCurrentConsoleFontEx(out, 0, &mut info) == 0 {
            return Value::Null;
        }
        let end = info
            .FaceName
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(info.FaceName.len());
        json!({
            "face": String::from_utf16_lossy(&info.FaceName[..end]),
            "width": info.dwFontSize.X, "height": info.dwFontSize.Y,
        })
    }

    /// Reads the rows just written, which end on the row above the cursor,
    /// and counts those that hold exactly the characters written.
    unsafe fn read_back(out: HANDLE, lines: &[String]) -> Value {
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
        if GetConsoleScreenBufferInfo(out, &mut info) == 0 {
            return Value::Null;
        }
        let first = i32::from(info.dwCursorPosition.Y) - lines.len() as i32;
        let mut matching = 0;
        let mut first_mismatch = Value::Null;
        for (i, line) in lines.iter().enumerate() {
            let want: Vec<u16> = plain(line).encode_utf16().collect();
            let mut got = vec![0u16; want.len()];
            let mut read = 0u32;
            let at = COORD {
                X: 0,
                Y: (first + i as i32) as i16,
            };
            let ok = first >= 0
                && ReadConsoleOutputCharacterW(
                    out,
                    got.as_mut_ptr(),
                    got.len() as u32,
                    at,
                    &mut read,
                ) != 0;
            if ok && got == want {
                matching += 1;
            } else if first_mismatch.is_null() {
                first_mismatch =
                    json!({"row": i, "read": read, "got": String::from_utf16_lossy(&got)});
            }
        }
        json!({
            "rows": lines.len(), "matching": matching, "first_mismatch": first_mismatch,
            "window_columns": info.srWindow.Right - info.srWindow.Left + 1,
            "window_rows": info.srWindow.Bottom - info.srWindow.Top + 1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a console with text colour `fg` and background `bg` shows for
    /// `lines`, as a greyscale image: each cell 8 pixels wide and 16 high, a
    /// half block filling its half exactly.
    fn screen(lines: &[String], fg: u8, bg: u8) -> (usize, usize, Vec<u8>) {
        const W: usize = 8;
        const H: usize = 16;
        const MARGIN: usize = 32;
        let columns = plain(&lines[0]).chars().count();
        let (width, height) = (columns * W + 2 * MARGIN, lines.len() * H + 2 * MARGIN);
        let mut image = vec![bg; width * height];
        for (row, line) in lines.iter().enumerate() {
            let (mut ink, mut paper) = (fg, bg);
            let mut column = 0;
            let mut rest = line.as_str();
            while let Some(c) = rest.chars().next() {
                if let Some(after) = rest.strip_prefix('\x1b') {
                    let end = after.find('m').expect("a colour sequence");
                    for code in after[1..end].split(';') {
                        match code {
                            "0" => (ink, paper) = (fg, bg),
                            "30" => ink = 0,
                            "40" => paper = 0,
                            "47" => paper = 255,
                            other => panic!("colour {other}"),
                        }
                    }
                    rest = &after[end + 1..];
                    continue;
                }
                let (top, bottom) = match c {
                    ' ' => (paper, paper),
                    '\u{2580}' => (ink, paper),
                    '\u{2584}' => (paper, ink),
                    '\u{2588}' => (ink, ink),
                    other => panic!("character {other:?}"),
                };
                for y in 0..H {
                    let shade = if y < H / 2 { top } else { bottom };
                    for x in 0..W {
                        image[(MARGIN + row * H + y) * width + MARGIN + column * W + x] = shade;
                    }
                }
                column += 1;
                rest = &rest[c.len_utf8()..];
            }
        }
        (width, height, image)
    }

    /// Whether the code reads as drawn, and whether it reads with dark and
    /// light exchanged.
    fn reads(variant: &str, fg: u8, bg: u8) -> (bool, bool) {
        let (width, height, image) = screen(&render(variant, PAYLOAD), fg, bg);
        let as_drawn = decode_luma(width, height, |x, y| image[y * width + x]);
        let exchanged = decode_luma(width, height, |x, y| 255 - image[y * width + x]);
        (
            as_drawn.contains(&PAYLOAD.to_owned()),
            exchanged.contains(&PAYLOAD.to_owned()),
        )
    }

    #[test]
    fn the_crates_drawing_reads_as_drawn_only_on_a_light_console() {
        assert_eq!(reads("half", 0, 255), (true, false));
        assert_eq!(reads("half", 255, 0), (false, true));
    }

    #[test]
    fn the_swapped_drawing_reads_as_drawn_only_on_a_dark_console() {
        assert_eq!(reads("half-swapped", 255, 0), (true, false));
        assert_eq!(reads("half-swapped", 0, 255), (false, true));
    }

    #[test]
    fn drawings_that_set_their_colours_read_on_either_console() {
        for variant in ["sgr", "cells"] {
            assert_eq!(reads(variant, 0, 255), (true, false), "{variant}, light");
            assert_eq!(reads(variant, 255, 0), (true, false), "{variant}, dark");
        }
    }

    #[test]
    fn plain_removes_the_colour_sequences_only() {
        assert_eq!(
            plain("\x1b[30;47m \u{2580}\u{2588}\x1b[0m"),
            " \u{2580}\u{2588}"
        );
    }
}
