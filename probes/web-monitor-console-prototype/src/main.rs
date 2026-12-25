//! PROTOTYPE for issue #2273, never merged.
//!
//! Three layouts of the web monitor console, switchable with `[` and `]`,
//! with made-up browsers and events. Nothing is real: no web monitor, no
//! clock (the code's time stands still), no opener, no hyperlink.
//!
//! `cargo run`                              the interactive prototype
//! `cargo run -- --sizes`                   what each layout needs for the QR code
//! `cargo run -- --dump A qr 80x24 [host]`  one screen as text
use qrcode::{QrCode, render::unicode::Dense1x2};
use ratatui::{
    Frame, Terminal,
    backend::TestBackend,
    crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    layout::{Constraint, Layout, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Paragraph, Wrap},
};

const NAMES: [&str; 3] = [
    "A  Stacked, pairing panel docks",
    "B  Two columns, pairing panel always there",
    "C  Pages, the QR code takes the page",
];
/// The smallest terminal each layout draws in (columns, rows), without the
/// prototype's own bar.
const MIN: [(u16, u16); 3] = [(62, 24), (102, 20), (60, 14)];
const HINT: &str = "Tab areas  ↑↓ move  p Pair  s QR code  o Open page  r Revoke  R Revoke all  \
                    a Answer prompt  ? Help  q Quit";
const WARNING: &str = "Show it only to your own device. Before you approve, compare the check \
                       number here with the one on your device. If they differ, or you did not \
                       scan it, cancel.";

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Addresses,
    Browsers,
    Passkeys,
    Events,
    Pair,
}

#[derive(Clone, Copy, PartialEq)]
enum Pairing {
    Idle,
    Code,
    Approval,
}

#[derive(Clone, Copy, PartialEq)]
enum Overlay {
    None,
    Help,
    Choose(usize),
    Revoke,
    RevokeAll,
    Quit,
}

type Browser = [&'static str; 8];

struct App {
    variant: usize,
    focus: Focus,
    row: usize,
    pairing: Pairing,
    overlay: Overlay,
    qr: bool,
    cancel_chosen: bool,
    /// 0 short, 1 long, 2 the longest allowed, 3 `localhost` only.
    host: usize,
    local: bool,
    note: String,
    opener: String,
    opener_fails: bool,
    upgrade: bool,
    prompt: bool,
    newer: usize,
    views: bool,
    browsers: Vec<Browser>,
}

fn app() -> App {
    App {
        variant: 0,
        focus: Focus::Browsers,
        row: 0,
        pairing: Pairing::Idle,
        overlay: Overlay::None,
        qr: false,
        cancel_chosen: true,
        host: 0,
        local: false,
        note: String::new(),
        opener: String::new(),
        opener_fails: false,
        upgrade: false,
        prompt: false,
        newer: 0,
        views: true,
        browsers: vec![
            ["●", "Firefox on Pixel 9", "b-7f3a91", "2 web views since 14:02", "now", "2026-12-01", "public", "on"],
            ["●", "Safari on iPad", "b-02c4de", "1 web view since 13:40", "now", "2026-11-18", "public", "off"],
            ["", "Chrome on work laptop", "b-9e11b0", "not connected", "yesterday", "2026-10-02", "localhost", "on"],
            ["", "Edge on old desktop", "b-44d0aa", "expires in 3 days", "2026-12-02", "2026-09-27", "localhost", "off"],
        ],
    }
}

fn host(index: usize) -> String {
    match index {
        0 => "web.example.com".into(),
        1 => "a-rather-long-host-name.tunnels.example.net:8443".into(),
        _ => format!("{0}.{0}.{0}.{1}:65535", "a".repeat(63), "b".repeat(61)),
    }
}

impl App {
    fn public(&self) -> bool {
        self.host < 3
    }
    fn address(&self) -> String {
        if self.public() && !self.local {
            format!("https://{}", host(self.host))
        } else {
            "http://localhost:7682".into()
        }
    }
    /// The QR code's rows, when the pairing's address has one.
    fn code(&self) -> Option<Vec<String>> {
        (self.public() && !self.local).then(|| qr(&format!("{}/#pair=7KQ2M4XP", self.address())))
    }
}

fn qr(link: &str) -> Vec<String> {
    static DRAWN: std::sync::Mutex<Vec<(String, Vec<String>)>> = std::sync::Mutex::new(Vec::new());
    let mut drawn = DRAWN.lock().unwrap();
    if let Some((_, rows)) = drawn.iter().find(|(known, _)| known == link) {
        return rows.clone();
    }
    let rows = draw_qr(link);
    drawn.push((link.to_owned(), rows.clone()));
    rows
}

fn draw_qr(link: &str) -> Vec<String> {
    let code = QrCode::new(link.as_bytes()).unwrap();
    let image = code.render::<Dense1x2>().quiet_zone(true).build();
    image.lines().map(str::to_owned).collect()
}

// ---------------------------------------------------------------- layout

#[derive(Default)]
struct Rects {
    header: Rect,
    tabs: Option<Rect>,
    addresses: Option<Rect>,
    browsers: Option<Rect>,
    passkeys: Option<Rect>,
    events: Option<Rect>,
    pair: Option<Rect>,
    hint: Rect,
}

fn wrapped(text: &str, width: u16) -> u16 {
    (text.chars().count() as u16).div_ceil(width.max(1)).max(1)
}

fn take(area: &mut Rect, rows: u16) -> Rect {
    let rows = rows.min(area.height);
    let taken = Rect { height: rows, ..*area };
    area.y += rows;
    area.height -= rows;
    taken
}

fn take_bottom(area: &mut Rect, rows: u16) -> Rect {
    let rows = rows.min(area.height);
    area.height -= rows;
    Rect { y: area.y + area.height, height: rows, ..*area }
}

fn rects(app: &App, area: Rect, show: bool) -> Rects {
    let mut body = area;
    let mut r = Rects {
        header: take(&mut body, 1 + u16::from(app.upgrade)),
        hint: take_bottom(&mut body, wrapped(HINT, area.width)),
        ..Rects::default()
    };
    let addresses = 3 + if app.public() { 2 } else { 1 };
    let panel = match app.pairing {
        Pairing::Idle if app.note.is_empty() => 0,
        Pairing::Idle => 3,
        _ => 8,
    };
    match app.variant {
        0 if show => {
            r.browsers = Some(take_bottom(&mut body, 5));
            r.pair = Some(body);
        }
        0 => {
            r.addresses = Some(take(&mut body, addresses));
            let spare = body.height.saturating_sub(7 + panel);
            let passkeys = if spare >= 4 { 4 } else { 0 };
            let events = spare - passkeys;
            let events = if events >= 4 { events.min(spare / 2 + 2) } else { 0 };
            r.events = (events > 0).then(|| take_bottom(&mut body, events));
            r.pair = (panel > 0).then(|| take_bottom(&mut body, panel));
            r.passkeys = (passkeys > 0).then(|| take_bottom(&mut body, passkeys));
            r.browsers = Some(body);
        }
        1 => {
            let wide = app.code().map_or(0, |code| code[0].chars().count() as u16 + 2);
            let right = if show { wide.max(42) } else { (area.width * 2 / 5).max(42) };
            let right = right.min(body.width.saturating_sub(60));
            let [mut left, mut right] =
                Layout::horizontal([Constraint::Fill(1), Constraint::Length(right)]).areas(body);
            r.addresses = Some(take(&mut left, addresses));
            r.passkeys = Some(take_bottom(&mut left, 4));
            r.browsers = Some(left);
            if show {
                r.pair = Some(right);
            } else {
                r.pair = Some(take(&mut right, 10));
                r.events = Some(right);
            }
        }
        _ => {
            r.tabs = Some(take(&mut body, 1));
            match app.focus {
                Focus::Addresses => r.addresses = Some(body),
                Focus::Events => r.events = Some(body),
                Focus::Pair => r.pair = Some(body),
                _ => {
                    r.passkeys = Some(take_bottom(&mut body, 4));
                    r.browsers = Some(body);
                }
            }
        }
    }
    r
}

/// Where the QR code and the text beside or below it go in the pairing
/// panel, when both show whole.
fn placed(inner: Rect, code: &[String], text: &[Line]) -> Option<(Rect, Rect)> {
    let (wide, high) = (code[0].chars().count() as u16, code.len() as u16);
    let rows = |width: u16| -> u16 {
        text.iter().map(|line| wrapped(&line.to_string(), width.saturating_sub(1))).sum()
    };
    let beside = inner.width.saturating_sub(wide + 2);
    if beside >= 34 && inner.height >= high.max(rows(beside)) {
        let qr = Rect { width: wide, height: high, ..inner };
        let text = Rect { x: inner.x + wide + 2, width: beside, ..inner };
        return Some((qr, text));
    }
    (inner.width >= wide && inner.height >= high + rows(inner.width)).then(|| {
        let mut rest = inner;
        let qr = take(&mut rest, high);
        (Rect { width: wide, ..qr }, rest)
    })
}

/// Whether a terminal of `area` shows the QR code whole in this layout.
fn fits(app: &App, area: Rect) -> bool {
    let Some(code) = app.code() else { return false };
    let (columns, rows) = MIN[app.variant];
    if area.width < columns || area.height < rows {
        return false;
    }
    let shown = App { focus: Focus::Pair, pairing: Pairing::Code, ..clone(app) };
    let Some(pair) = rects(&shown, area, true).pair else { return false };
    let inner = if app.variant == 2 { pair } else { Block::bordered().inner(pair) };
    let left = rects(&shown, area, true).browsers.map_or(60, |b| b.width);
    (app.variant != 1 || left >= 60) && placed(inner, &code, &pair_text(&shown, true, "")).is_some()
}

fn clone(app: &App) -> App {
    App { note: app.note.clone(), opener: app.opener.clone(), browsers: app.browsers.clone(), ..*app }
}

/// The smallest terminal of at least `columns` that shows the QR code.
fn need(app: &App, columns: u16) -> Option<(u16, u16)> {
    (columns..260).find_map(|columns| {
        (10..120).find(|rows| fits(app, Rect::new(0, 0, columns, *rows))).map(|rows| (columns, rows))
    })
}

// ---------------------------------------------------------------- drawing

fn frame(title: &str, focused: bool) -> Block<'_> {
    let block = Block::bordered().title(format!(" {title} "));
    if focused { block.border_type(BorderType::Double).bold() } else { block }
}

fn button(label: &str, chosen: bool) -> Span<'static> {
    if chosen {
        Span::from(format!("▶[ {label} ]◀")).reversed().bold()
    } else {
        Span::from(format!(" [ {label} ] "))
    }
}

fn pair_text(app: &App, show: bool, unavailable: &str) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    match app.pairing {
        Pairing::Idle => {
            if !app.note.is_empty() {
                lines.push(Line::from(app.note.clone()));
            }
            if app.variant != 0 {
                lines.push(Line::from("No pairing is outstanding. Press p to pair a browser."));
            }
        }
        Pairing::Code => {
            lines.push(Line::from(vec![
                "Pairing code: ".into(),
                "7KQ2 M4XP".bold(),
                "   good for 1:47".into(),
            ]));
            lines.push(Line::from(format!("Enter it at {}", app.address())));
            lines.push(Line::from(vec![
                "Open the pairing page".underlined(),
                "  (o)".into(),
            ]));
            if !app.opener.is_empty() {
                lines.push(Line::from(app.opener.clone()));
            }
            if app.code().is_none() {
            } else if show {
                lines.push(Line::from("s  Hide QR code"));
            } else if unavailable.is_empty() {
                lines.push(Line::from("s  Show QR code (keep your screen private)"));
            } else {
                lines.push(Line::from(format!("s  Show QR code: not available. {unavailable}")).dim());
            }
            lines.push(Line::from("p  Cancel pairing"));
            if show {
                lines.push(Line::from(""));
                lines.push(Line::from("Anyone who can see this code can ask to pair.").bold());
                lines.push(Line::from(WARNING));
            }
        }
        Pairing::Approval => {
            lines.push(Line::from("A browser entered the code and asks to be paired."));
            lines.push(Line::from(vec!["Check number: ".into(), "4815".bold()]));
            lines.push(Line::from(format!("Address used: {}", app.address())));
            lines.push(Line::from(vec!["Name: ".into(), "Firefox on Pixel 9      ".underlined()]));
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                button("Approve", !app.cancel_chosen),
                "  ".into(),
                button("Cancel", app.cancel_chosen),
            ]));
        }
    }
    lines
}

fn pair_panel(f: &mut Frame, area: Rect, app: &App, show: bool, unavailable: &str) {
    let title = match app.pairing {
        Pairing::Idle => "Pairing",
        Pairing::Code => "Pairing: waiting for a browser",
        Pairing::Approval => "Pairing: approve?",
    };
    let block = frame(title, app.focus == Focus::Pair);
    // Layout C draws the QR code with no frame, to save two rows.
    let inner = if show && app.variant == 2 { area } else { block.inner(area) };
    if inner != area {
        f.render_widget(block, area);
    }
    let text = pair_text(app, show, unavailable);
    let mut at = inner;
    if let (true, Some(code)) = (show, app.code()) {
        if let Some((qr, beside)) = placed(inner, &code, &text) {
            let rows: Vec<Line> = code.into_iter().map(Line::from).collect();
            let colours = Style::new().fg(Color::Black).bg(Color::White);
            f.render_widget(Paragraph::new(rows).style(colours), qr);
            at = beside;
        }
    }
    f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), at);
}

fn addresses(f: &mut Frame, area: Rect, app: &App) {
    let mut lines = vec![Line::from(
        "http://localhost:7682   Only programs on this machine can reach it.",
    )];
    if app.public() {
        let state = if app.prompt { "transport tailscale: sign-in needed" } else { "tailscale" };
        lines.push(Line::from(format!(
            "https://{}   {state}   Tailscale can read and change everything sent through this \
             address. Open to anyone.",
            host(app.host)
        )));
    }
    lines.push(Line::from("Stop a transport you started when the web monitor stops.").dim());
    f.render_widget(Paragraph::new(lines).block(frame("Addresses", app.focus == Focus::Addresses)), area);
}

fn browsers(f: &mut Frame, area: Rect, app: &App) {
    let width = area.width.saturating_sub(2);
    // (title, width, index, the inner width from which it shows)
    let columns: Vec<(&str, usize, usize, u16)> = [
        ("BROWSER", 22, 1, 0),
        ("ID", 10, 2, 0),
        ("STATE", 25, 3, 0),
        ("NOTIFY", 7, 7, 66),
        ("LAST USED", 11, 4, 77),
        ("PAIRED", 11, 5, 88),
        ("ADDRESS", 10, 6, 98),
    ]
    .into_iter()
    .filter(|column| width >= column.3)
    .collect();
    let row = |mark: &str, cells: &dyn Fn(usize) -> String| {
        let mut text = format!("{mark:<2}");
        for (_, wide, index, _) in &columns {
            text.push_str(&format!("{:<wide$}", cells(*index)));
        }
        text
    };
    let mut lines = vec![Line::from(row("", &|index| {
        columns.iter().find(|c| c.2 == index).map_or("", |c| c.0).to_owned()
    }))
    .dim()];
    if app.browsers.is_empty() {
        lines.push(Line::from("No browser is paired. Press p to pair one."));
    }
    for (index, browser) in app.browsers.iter().enumerate() {
        let line = Line::from(row(browser[0], &|cell| browser[cell].to_owned()));
        let chosen = index == app.row && app.focus == Focus::Browsers;
        lines.push(if chosen { line.reversed() } else { line });
    }
    f.render_widget(
        Paragraph::new(lines).block(frame("Paired browsers", app.focus == Focus::Browsers)),
        area,
    );
}

fn passkeys(f: &mut Frame, area: Rect, app: &App) {
    let lines = vec![
        Line::from("  PASSKEY               ID        ADDED").dim(),
        Line::from("  YubiKey 5C            k-51be07  2026-11-30"),
    ];
    f.render_widget(Paragraph::new(lines).block(frame("Passkeys", app.focus == Focus::Passkeys)), area);
}

fn events(f: &mut Frame, area: Rect, app: &App) {
    let all = [
        "── 2026-12-24 ──",
        "22:41:10 browser paired: Edge on old desktop (b-44d0aa) at localhost",
        "23:02:55 too many wrong sign-ins from one address; it waits 30 seconds",
        "── 2026-12-25 ──",
        "09:12:03 serving at http://localhost:7682",
        "09:12:04 transport tailscale reported https://web.example.com",
        "13:40:19 web view connected: Safari on iPad (b-02c4de)",
        "14:02:07 web view connected: Firefox on Pixel 9 (b-7f3a91)",
        "14:02:31 web view connected: Firefox on Pixel 9 (b-7f3a91)",
        "14:20:44 pairing started from c2 web pair",
        "14:22:44 the pairing code ran out; nobody entered it",
        "14:31:02 browser revoked from the web monitor console: Brave on tablet (b-1c0f3e)",
    ];
    let rows = usize::from(area.height.saturating_sub(2));
    let end = all.len() - app.newer.min(all.len() - 1);
    let lines: Vec<Line> = all[end.saturating_sub(rows)..end].iter().map(|e| Line::from(*e)).collect();
    let mut block = frame("Recent events (the full record: ~/.local/state/climon2/web.log)", app.focus == Focus::Events);
    if app.newer > 0 {
        block = block.title_bottom(Line::from(format!(" ▼ {} newer below (End) ", app.newer)).bold().right_aligned());
    }
    f.render_widget(Paragraph::new(lines).block(block), area);
}

fn popup(f: &mut Frame, area: Rect, title: &str, lines: Vec<Line>) {
    let width = (lines.iter().map(Line::width).max().unwrap_or(0) as u16 + 4).min(area.width);
    let height = (lines.len() as u16 + 2).min(area.height);
    let rect = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    };
    f.render_widget(Clear, rect);
    let block = Block::bordered().border_type(BorderType::Double).title(format!(" {title} "));
    f.render_widget(Paragraph::new(lines).block(block), rect);
}

fn confirm(app: &App, action: &str) -> Line<'static> {
    Line::from(vec![button(action, !app.cancel_chosen), "  ".into(), button("Cancel", app.cancel_chosen)])
}

fn overlay(f: &mut Frame, area: Rect, app: &App) {
    match app.overlay {
        Overlay::None => {}
        Overlay::Help => popup(f, area, "Help (any key closes)", vec![
            Line::from("Tab, Shift+Tab     Move between areas"),
            Line::from("Arrows, PageUp...  Move and scroll within an area"),
            Line::from("p                  Pair a browser, or cancel the pairing"),
            Line::from("s                  Show or hide the QR code"),
            Line::from("o                  Open the pairing page on this machine"),
            Line::from("r                  Revoke the chosen row"),
            Line::from("Shift+R            Revoke all"),
            Line::from("a                  Answer transport prompt"),
            Line::from("Enter              Press the chosen button"),
            Line::from("Escape             Close a confirmation, or cancel in the pairing panel"),
            Line::from("q, Ctrl+C          Quit"),
            Line::from(""),
            Line::from("To rename a browser: c2 web edit <browser> --name <name>"),
            Line::from("To turn its notifications off: c2 web edit <browser> --mute"),
        ]),
        Overlay::Choose(chosen) => {
            let mut lines = vec![Line::from("Which address will the browser use?"), Line::from("")];
            for (index, address) in [format!("https://{}", host(app.host)), "http://localhost:7682".into()].iter().enumerate() {
                let short: String = address.chars().take(60).collect();
                let line = Line::from(format!("  {short}  "));
                lines.push(if index == chosen { line.reversed() } else { line });
            }
            popup(f, area, "Pair a browser", lines);
        }
        Overlay::Revoke => {
            let browser = app.browsers[app.row];
            popup(f, area, "Revoke this browser?", vec![
                Line::from(format!("{} ({}), paired at {}", browser[1], browser[2], browser[6])),
                Line::from("2 web views will close."),
                Line::from(""),
                confirm(app, "Revoke"),
            ]);
        }
        Overlay::RevokeAll => popup(f, area, "Revoke all?", vec![
            Line::from(format!("{} browsers and 1 passkey will be revoked.", app.browsers.len())),
            Line::from("3 web views will close."),
            Line::from("The outstanding pairing code will be cancelled."),
            Line::from("The notification sending key will be deleted."),
            Line::from(""),
            confirm(app, "Revoke all"),
        ]),
        Overlay::Quit => popup(f, area, "Stop the web monitor?", vec![
            Line::from("3 web views will close."),
            Line::from(""),
            confirm(app, "Stop"),
        ]),
    }
}

/// Draws the console and says whether the QR code fits this terminal.
fn draw(f: &mut Frame, app: &App) -> bool {
    let mut area = f.area();
    let bar = take_bottom(&mut area, 2);
    let fit = fits(app, area);
    let unavailable = if fit || app.code().is_none() {
        String::new()
    } else {
        match need(app, area.width).or_else(|| need(app, 20)) {
            Some((columns, rows)) => format!("The QR code needs a terminal of {columns}×{rows}."),
            None => "The address is too long for a QR code.".to_owned(),
        }
    };
    let state = format!(
        " PROTOTYPE {}   {}×{}   QR code: {}\n [ ] layout  l address length  b browser enters code  u upgrade line  f opener fails  t prompt  e newer events  w web views",
        NAMES[app.variant],
        area.width,
        area.height,
        if app.code().is_none() { "none at localhost".to_owned() } else if fit { "fits".to_owned() } else { unavailable.clone() },
    );
    f.render_widget(Paragraph::new(state).style(Style::new().fg(Color::White).bg(Color::Magenta)), bar);

    let (columns, rows) = MIN[app.variant];
    if area.width < columns || area.height < rows {
        let text = if app.views {
            "The terminal is too small. 3 web views are connected: enlarge the terminal to quit \
             with q, or press Ctrl+C to stop now"
                .to_owned()
        } else {
            format!("The terminal is too small for the web monitor console (it needs {columns}×{rows})")
        };
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), area);
        return fit;
    }
    let show = app.qr && fit && app.pairing == Pairing::Code;
    let r = rects(app, area, show);
    let mut header = vec![Line::from(
        "c2 web 0.9.0 · port 7682 · notifications on in 2 browsers (Apple, Mozilla)",
    )
    .bold()];
    if app.upgrade {
        header.push(Line::from("Upgrade to version 0.9.1 is waiting: config.toml is invalid").reversed());
    }
    f.render_widget(Paragraph::new(header), r.header);
    if let Some(tabs) = r.tabs {
        let page = |name: &str, here: bool| {
            if here { Span::from(format!("[ {name} ]")).reversed().bold() } else { Span::from(format!("  {name}  ")) }
        };
        let pair = match app.pairing {
            Pairing::Idle => "Pair",
            Pairing::Code => "Pair ● code 1:47",
            Pairing::Approval => "Pair ● APPROVE?",
        };
        f.render_widget(
            Line::from(vec![
                page(&format!("Browsers {}", app.browsers.len()), matches!(app.focus, Focus::Browsers | Focus::Passkeys)),
                page(if app.prompt { "Addresses ● sign-in needed" } else { "Addresses 2" }, app.focus == Focus::Addresses),
                page(if app.newer > 0 { "Events ● new" } else { "Events" }, app.focus == Focus::Events),
                page(pair, app.focus == Focus::Pair),
            ]),
            tabs,
        );
    }
    if let Some(area) = r.addresses {
        addresses(f, area, app);
    }
    if let Some(area) = r.browsers {
        browsers(f, area, app);
    }
    if let Some(area) = r.passkeys {
        passkeys(f, area, app);
    }
    if let Some(area) = r.events {
        events(f, area, app);
    }
    if let Some(area) = r.pair {
        pair_panel(f, area, app, show, &unavailable);
    }
    f.render_widget(Paragraph::new(HINT).wrap(Wrap { trim: true }).dim(), r.hint);
    overlay(f, area, app);
    fit
}

// ---------------------------------------------------------------- keys

fn end(app: &mut App, note: &str) {
    app.pairing = Pairing::Idle;
    app.qr = false;
    app.opener.clear();
    app.note = note.to_owned();
    if app.variant == 0 && app.focus == Focus::Pair {
        app.focus = Focus::Browsers;
    }
}

fn start(app: &mut App, local: bool) {
    app.local = local;
    app.pairing = Pairing::Code;
    app.focus = Focus::Pair;
    app.overlay = Overlay::None;
    app.note.clear();
}

/// Handles a key and says whether the console quits.
fn key(app: &mut App, code: KeyCode) -> bool {
    // The prototype's own keys.
    match code {
        KeyCode::Char(']') => app.variant = (app.variant + 1) % 3,
        KeyCode::Char('[') => app.variant = (app.variant + 2) % 3,
        KeyCode::Char('l') => app.host = (app.host + 1) % 4,
        KeyCode::Char('u') => app.upgrade = !app.upgrade,
        KeyCode::Char('f') => app.opener_fails = !app.opener_fails,
        KeyCode::Char('t') => app.prompt = !app.prompt,
        KeyCode::Char('e') => app.newer = (app.newer + 3) % 9,
        KeyCode::Char('w') => app.views = !app.views,
        KeyCode::Char('b') if app.pairing == Pairing::Code => {
            app.pairing = Pairing::Approval;
            app.qr = false;
            app.overlay = Overlay::None;
            app.cancel_chosen = true;
            app.focus = Focus::Pair;
        }
        _ => {}
    }
    if app.overlay == Overlay::Help {
        app.overlay = Overlay::None;
        return false;
    }
    let toggles = matches!(code, KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right);
    if app.pairing == Pairing::Approval {
        match code {
            _ if toggles => app.cancel_chosen = !app.cancel_chosen,
            KeyCode::Enter if !app.cancel_chosen => {
                app.browsers.push(["", "Firefox on Pixel 9 (2)", "b-e09a17", "not connected", "now", "2026-12-25", "public", "off"]);
                let note = format!("Paired: Firefox on Pixel 9 (2) at {}", app.address());
                end(app, &note);
            }
            KeyCode::Enter | KeyCode::Esc => end(app, "Pairing cancelled"),
            _ => {}
        }
        return false;
    }
    match app.overlay {
        Overlay::Choose(chosen) => {
            match code {
                KeyCode::Up | KeyCode::Down => app.overlay = Overlay::Choose(1 - chosen),
                KeyCode::Enter => start(app, chosen == 1),
                KeyCode::Esc => app.overlay = Overlay::None,
                _ => {}
            }
            return false;
        }
        Overlay::Revoke | Overlay::RevokeAll | Overlay::Quit => {
            let was = app.overlay;
            match code {
                _ if toggles => app.cancel_chosen = !app.cancel_chosen,
                KeyCode::Esc => app.overlay = Overlay::None,
                KeyCode::Enter => {
                    app.overlay = Overlay::None;
                    if !app.cancel_chosen {
                        match was {
                            Overlay::Quit => return true,
                            Overlay::Revoke => {
                                app.browsers.remove(app.row);
                                app.row = 0;
                            }
                            _ => app.browsers.clear(),
                        }
                    }
                }
                _ => {}
            }
            return false;
        }
        _ => {}
    }
    let areas = |app: &App| {
        let mut areas = vec![Focus::Browsers, Focus::Passkeys, Focus::Addresses, Focus::Events];
        if app.variant != 0 || app.pairing != Pairing::Idle {
            areas.push(Focus::Pair);
        }
        areas
    };
    let step = |app: &mut App, by: usize| {
        let areas = areas(app);
        let at = areas.iter().position(|a| *a == app.focus).unwrap_or(0);
        app.focus = areas[(at + by) % areas.len()];
    };
    match code {
        KeyCode::Tab => step(app, 1),
        KeyCode::BackTab => step(app, areas(app).len() - 1),
        KeyCode::Up => app.row = app.row.saturating_sub(1),
        KeyCode::Down => app.row = (app.row + 1).min(app.browsers.len().saturating_sub(1)),
        KeyCode::End => app.newer = 0,
        KeyCode::Char('?') => app.overlay = Overlay::Help,
        KeyCode::Char('p') if app.pairing == Pairing::Code => end(app, "Pairing cancelled"),
        KeyCode::Esc if app.pairing == Pairing::Code && app.focus == Focus::Pair => {
            end(app, "Pairing cancelled");
        }
        KeyCode::Char('p') if app.public() => app.overlay = Overlay::Choose(0),
        KeyCode::Char('p') => start(app, true),
        KeyCode::Char('s') if app.pairing == Pairing::Code => {
            app.qr = !app.qr;
            app.focus = Focus::Pair;
        }
        KeyCode::Char('o') if app.pairing == Pairing::Code => {
            app.opener = if app.opener_fails {
                "Nothing here could open the page. The code is still good.".to_owned()
            } else {
                String::new()
            };
        }
        KeyCode::Char('r') if !app.browsers.is_empty() => {
            app.overlay = Overlay::Revoke;
            app.cancel_chosen = true;
        }
        KeyCode::Char('R') => {
            app.overlay = Overlay::RevokeAll;
            app.cancel_chosen = true;
        }
        KeyCode::Char('q') if app.views => {
            app.overlay = Overlay::Quit;
            app.cancel_chosen = true;
        }
        KeyCode::Char('q') => return true,
        _ => {}
    }
    false
}

// ---------------------------------------------------------------- running

fn dump(arguments: &[String]) {
    let mut app = app();
    app.variant = "ABC".find(arguments[0].as_str()).unwrap();
    let (columns, rows) = arguments[2].split_once('x').unwrap();
    app.host = arguments.get(3).map_or(0, |host| host.parse().unwrap());
    let keys: &[char] = match arguments[1].as_str() {
        "idle" => &[],
        "code" => &['p', '\n'],
        "qr" => &['p', '\n', 's'],
        "approval" => &['p', '\n', 'b'],
        "revoke" => &['r'],
        "all" => &['R'],
        "quit" => &['q'],
        "help" => &['?'],
        "upgrade" => &['u', 't', 'e'],
        other => panic!("no state {other}"),
    };
    for key_ in keys {
        let code = if *key_ == '\n' { KeyCode::Enter } else { KeyCode::Char(*key_) };
        if !(code == KeyCode::Enter && app.overlay == Overlay::None) {
            key(&mut app, code);
        }
    }
    let backend = TestBackend::new(columns.parse().unwrap(), rows.parse::<u16>().unwrap() + 2);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| { draw(f, &app); }).unwrap();
    let buffer = terminal.backend().buffer();
    for y in 0..buffer.area.height - 2 {
        let line: String = (0..buffer.area.width).map(|x| buffer[(x, y)].symbol()).collect();
        println!("{}", line.trim_end());
    }
}

fn sizes() {
    for host_ in 0..3 {
        let mut app = app();
        app.host = host_;
        let code = app.code().unwrap();
        println!(
            "address of {} bytes: QR code {}×{}",
            app.address().len(),
            code[0].chars().count(),
            code.len()
        );
        for variant in 0..3 {
            app.variant = variant;
            let narrow = need(&app, 20);
            let low = (10..120).find_map(|rows| {
                (20..260).find(|c| fits(&app, Rect::new(0, 0, *c, rows))).map(|c| (c, rows))
            });
            println!(
                "  {}: narrowest {narrow:?}, lowest {low:?}, fits 80×24: {}",
                &NAMES[variant][..1],
                fits(&app, Rect::new(0, 0, 80, 24))
            );
        }
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("--sizes") => return sizes(),
        Some("--dump") => return dump(&arguments[1..]),
        _ => {}
    }
    let mut terminal = ratatui::init();
    let mut app = app();
    loop {
        let mut fit = true;
        terminal.draw(|f| fit = draw(f, &app)).unwrap();
        if app.qr && !fit {
            app.qr = false;
        }
        let Event::Key(pressed) = event::read().unwrap() else { continue };
        if pressed.kind != KeyEventKind::Press {
            continue;
        }
        let stop = pressed.modifiers.contains(KeyModifiers::CONTROL) && pressed.code == KeyCode::Char('c');
        if stop || key(&mut app, pressed.code) {
            break;
        }
    }
    ratatui::restore();
}
