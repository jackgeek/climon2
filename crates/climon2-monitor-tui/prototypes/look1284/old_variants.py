#!/usr/bin/env python3
"""PROTOTYPE, throw away. The first version of this prototype, kept so the
prototype menu (F12, v) can show the old row variants A to D. Never merged.

The shared terminal prototype for the map "Chart the TUI improvements drawn
from the web view prototype" (#1284). Each look ticket of that map adds to
it. Nothing is connected to a daemon; every session is made up.

Question now (#1285): what does one session's row look like in the small
sessions drawer, and how is the highlighted row shown?

Variants of the small drawer's row (Left/Right switch):
  A  Today, as built: status / name / title / separator, the highlight
     reverses every line, separator too, and stays after focus leaves.
  B  The web view's row: two lines of one height (name or title + status,
     then title + machine), the session's colour as an edge on the right of
     every row, a separator the highlight never covers, the highlight only
     while the drawer has the keys, and a line over the session saying so.
  C  Coloured gutter: two lines, the session's colour as a bar on the left of
     every row, the name in its colour, no separators, the highlight a
     background fill (a stronger tint) so inverted labels keep their look;
     the drawer's frame says where keys go.
  D  One line per row: colour bar, a status mark, name or title; the label
     itself moves to the status drawer. Focus dims the session and the hint
     slot says where keys go.
  E  The owner's mockup (2026-12-17), the default: as close to the web view
     as a character grid gets. One band (the drawer's heading `c2 ⌕ ≪`, then
     the header); the session in a half-block frame of its colour with a
     cell of padding; three-line rows on a four-line pitch, the status and
     the machine at the right; the selected row framed in its colour with
     ▶ ◀, joined to the session's frame like a tab; the annotations editor
     under the session. While the drawer has the keys the highlighted row is
     filled and the session frame's bottom edge says where keys go.

Run:  python3 crates/climon2-monitor-tui/prototypes/tui_look_1284.py

Keys: Left/Right  variant            Tab   focus in / out of the drawer (Ctrl+S)
      Up/Down     move the highlight (focus in the drawer)
      Enter       switch to the highlighted row   Esc  focus back to the session
      c  chrome on/off   t  pretend the host gave no colour reply (no tint)
      + / -  drawer width   h  hide the bar
  E only: a  annotations editor   d  drawer shown/hidden
          f  highlight: brightened (24-bit, the default) / reversed   n  name in its colour or plain
      q  quit
"""
import os
import re
import select
import signal
import sys
import termios
import tty

# ---------------------------------------------------------------- colours
FG = {"default": "39", "black": "30", "red": "31", "green": "32", "yellow": "33",
      "blue": "34", "magenta": "35", "cyan": "36", "white": "37",
      "bright-black": "90", "bright-red": "91", "bright-green": "92",
      "bright-yellow": "93", "bright-blue": "94", "bright-magenta": "95",
      "bright-cyan": "96", "bright-white": "97"}

# (colour, bold, inverted) per state: session-status.md, "How the labels are drawn"
STATE = {
    "Needs attention": ("yellow", True, True),
    "Acknowledged": ("cyan", False, True),
    "Running": ("blue", False, True),
    "Idle": ("default", False, True),
    "Failed (exit 2)": ("red", False, False),
    "Succeeded": ("green", False, False),
    "Starting": ("bright-black", False, False),
    "Disconnected": ("bright-black", False, False),
    "Link lost": ("red", False, False),
    "Terminating": ("red", False, False),
}

# variant D's one-cell marks (made up for the prototype)
MARK = {
    "Needs attention": ("!", "yellow", True, True),
    "Acknowledged": ("●", "cyan", False, False),
    "Running": ("●", "blue", False, False),
    "Idle": ("○", "default", False, False),
    "Failed (exit 2)": ("✗", "red", False, False),
    "Succeeded": ("✓", "green", False, False),
    "Starting": ("…", "bright-black", False, False),
    "Disconnected": ("◌", "bright-black", False, False),
    "Link lost": ("↯", "red", False, False),
    "Terminating": ("–", "red", False, False),
}


def sgr(color="default", bold=False, inverted=False, extra=None):
    parts = [FG[color]]
    if bold:
        parts.append("1")
    if inverted:
        parts.append("7")
    if extra:
        parts.append(extra)
    return ";".join(parts)


def ink(c):
    """A session colour as text: black reads as bright black (#1210)."""
    if c is None:
        return "default"
    return "bright-black" if c == "black" else c


# The web view's status pills (prototype/web-view-look-1139, look.css): one
# shape everywhere; Needs attention the one solid pill; Running a quiet green
# fill; the rest coloured text. (colour, kind): solid | quiet | text.
WEB_STATE = {
    "Needs attention": ("yellow", "solid"),
    "Running": ("green", "quiet"),
    "Idle": ("white", "text"),
    "Disconnected": ("white", "text"),
    "Succeeded": ("green", "text"),
    "Link lost": ("red", "text"),
    "Failed (exit 2)": ("red", "text"),
    "Terminating": ("red", "text"),
    "Acknowledged": ("cyan", "text"),
    "Starting": ("bright-black", "text"),
}


def pill(label):
    return f" {label} "


def pill_sgr(label, ui, bright=False):
    """A status pill; bright: on the brightened highlight, brightened too."""
    c, kind = WEB_STATE[label]
    fg, bg = ui.colours if ui.colours else (None, None)
    if kind == "solid":
        if bright and c in PALETTE:
            fill = mix((fg, PALETTE[c]), 0.22)
            return "1;38;2;%d;%d;%d;" % bg + bg_sgr(fill)
        return sgr(c, bold=True, inverted=True)
    if kind == "quiet" and ui.colours and c in PALETTE:
        quiet = mix((PALETTE[c], bg), 0.30)
        if bright:
            quiet = mix((fg, quiet), 0.22)
        return sgr(c) + ";" + bg_sgr(quiet)
    if bright:
        return sgr(c) + ";" + bg_sgr(ui.strong)
    return sgr(c)


def padded(label):
    return f" {label} " if STATE[label][2] else label


def state_sgr(label):
    c, b, i = STATE[label]
    return sgr(c, b, i)


MUTED = sgr("bright-black")
REV = "7"

# ---------------------------------------------------------------- data
# The owner's mockup (2026-12-17) first, as the web view prototype has them,
# then a few more to cover black, Unicode, a long machine name and Failed.
G, B_, M_, Y_ = "32", "34", "35", "33"
SESSIONS = [
    dict(name="api", title="vim notes.txt", status="Needs attention", color="cyan", machine="laptop",
         note="The api is currently under development",
         lines=[("$ ls", ""), ([("src", B_), ("  ", ""), ("docs", B_), ("  Cargo.toml  README.md", "")], None),
                ("$ cargo build", ""), ([("   ", ""), ("Compiling", G), (" climon2-web v0.1.0", "")], None),
                ([("    ", ""), ("Finished", G), (" dev profile in 4.2s", "")], None), ("$ ", "")]),
    dict(name=None, title="cargo test --workspace", status="Running", color=None, machine=None, note="",
         lines=[([("   ", ""), ("Compiling", G), (" climon2-vt v0.1.0", "")], None),
                ([("     ", ""), ("Running", G), (" unittests src/lib.rs", "")], None), ("", ""),
                ("running 412 tests", ""), ("." * 60, "")]),
    dict(name="web", title="npm run dev", status="Running", color="magenta", machine="laptop", note="Port 5173.",
         lines=[([("  ", ""), ("VITE", M_), (" v6.0.1  ready in 212 ms", "")], None), ("", ""),
                ("  ➜  Local:   http://localhost:5173/", "")]),
    dict(name="dash", title="btop", status="Running", color="blue", machine=None, note="",
         lines=[(" cpu ▁▂▃▅▇▅▃▂▁▂▃▅▆▇█▇▆▅▃ 38%", ""), (" mem ████████░░░░░░░░ 41%", "")]),
    dict(name="logs", title="tail -f server.log", status="Idle", color="yellow", machine=None,
         note="Long scrollback: scroll to the top to see the cut.",
         lines=[([("12:0%d:%02d " % (i % 10, i % 60), "90"), ("WARN" if i % 17 == 0 else "INFO", Y_ if i % 17 == 0 else G),
                  (" request %d handled in %dms" % (1000 + i, (i * 7) % 93), "")], None) for i in range(200, 240)]),
    dict(name="deploy", title="./deploy.sh staging", status="Succeeded", color="green", machine=None, note="",
         lines=[("Uploading… done", ""), ("Migrating… done", ""), ("Deployed staging in 48s", G)]),
    dict(name=None, title="make all", status="Link lost", color=None, machine="buildbox", note="",
         lines=[("$ make all", ""), ("cc -O2 -c main.c", ""), ("cc -O2 -c vt.c", "")]),
    dict(name="データベース", title="psql prod", status="Acknowledged", color="black", machine=None, note="",
         lines=[("prod=# select count(*) from sessions;", ""), (" count ", ""), ("-------", ""), ("  4096", "")]),
    dict(name="tests", title="pytest -x tests/integration/test_relay_failover.py", status="Starting",
         color="bright-yellow", machine="a-very-long-machine-name", note="", lines=[]),
    dict(name=None, title="make test", status="Failed (exit 2)", color="red", machine=None, note="",
         lines=[("make: *** [test] Error 2", "31")]),
]

SESSION_TEXT = [
    "  1 # Release notes",
    "  2 ",
    "  3 - Sessions drawer replaces the selector.",
    "  4 - Toasts move anywhere in the viewport.",
    "  5 - Annotations: name, colour and note.",
    "  6 ",
    "  7 TODO: ask Sam about the deploy window",
    "  8 ",
]


def label(s):
    return f"{s['name']} • {s['title']}" if s["name"] else s["title"]


# ---------------------------------------------------------------- cell width
def cw(ch):
    o = ord(ch)
    if (0x1100 <= o <= 0x115F or 0x2E80 <= o <= 0xA4CF or 0xAC00 <= o <= 0xD7A3
            or 0xF900 <= o <= 0xFAFF or 0xFF00 <= o <= 0xFF60 or 0xFFE0 <= o <= 0xFFE6):
        return 2
    return 1


def width(text):
    return sum(cw(c) for c in text)


def cut(text, w):
    """Cut to w cells with a cell-safe …."""
    if w <= 0:
        return ""
    if width(text) <= w:
        return text
    out, n = "", 0
    for ch in text:
        if n + cw(ch) > w - 1:
            break
        out += ch
        n += cw(ch)
    return out + "…"


# ---------------------------------------------------------------- terminal colours (for the tint)
def query_colours():
    fd = sys.stdin.fileno()
    os.write(sys.stdout.fileno(), b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b]4;2;?\x1b\\\x1b]4;3;?\x1b\\\x1b[c")
    buf = b""
    while True:
        r, _, _ = select.select([fd], [], [], 1.0)
        if not r:
            break
        buf += os.read(fd, 4096)
        if re.search(rb"\x1b\[\?[\d;]*c", buf):
            break
    found = {}
    for m in re.finditer(rb"\x1b\](1[01]);rgb:([0-9a-fA-F]+)/([0-9a-fA-F]+)/([0-9a-fA-F]+)", buf):
        chans = []
        for h in m.groups()[1:]:
            chans.append(round(int(h, 16) * 255 / (16 ** len(h) - 1)))
        found[m.group(1)] = tuple(chans)
    for m in re.finditer(rb"\x1b\]4;([23]);rgb:([0-9a-fA-F]+)/([0-9a-fA-F]+)/([0-9a-fA-F]+)", buf):
        name = {b"2": "green", b"3": "yellow"}[m.group(1)]
        PALETTE[name] = tuple(round(int(h, 16) * 255 / (16 ** len(h) - 1)) for h in m.groups()[1:])
    if b"10" in found and b"11" in found:
        return found[b"10"], found[b"11"]
    return None


PALETTE = {}


def mix(colours, amount):
    if not colours:
        return None
    fg, bg = colours
    return tuple(round(b + (f - b) * amount) for f, b in zip(fg, bg))


def bg_sgr(rgb):
    return "48;2;%d;%d;%d" % rgb


# ---------------------------------------------------------------- canvas
class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.cells = [[[" ", ""] for _ in range(w)] for _ in range(h)]

    def put(self, x, y, text, style=""):
        if not 0 <= y < self.h:
            return x
        for ch in text:
            n = cw(ch)
            if 0 <= x and x + n <= self.w:
                self.cells[y][x] = [ch, style]
                if n == 2:
                    self.cells[y][x + 1] = ["", style]
            x += n
        return x

    def fill(self, x, y, w, h, style=""):
        for yy in range(y, y + h):
            self.put(x, yy, " " * max(0, w), style)

    def under(self, x, y, w, h, rgb):
        """Lay a background under a region, where no background is set yet."""
        tail = bg_sgr(rgb)
        for yy in range(max(0, y), min(self.h, y + h)):
            for xx in range(max(0, x), min(self.w, x + w)):
                cell = self.cells[yy][xx]
                if "48;" not in cell[1]:
                    cell[1] = (cell[1] + ";" + tail) if cell[1] else tail

    def add(self, x, y, w, h, attr):
        for yy in range(max(0, y), min(self.h, y + h)):
            for xx in range(max(0, x), min(self.w, x + w)):
                cell = self.cells[yy][xx]
                cell[1] = (cell[1] + ";" + attr) if cell[1] else attr

    def render(self):
        out = ["\x1b[H"]
        for y, row in enumerate(self.cells):
            out.append("\x1b[%d;1H\x1b[0m" % (y + 1))
            cur = None
            for ch, st in row:
                if ch == "":
                    continue
                if st != cur:
                    out.append("\x1b[0;%sm" % st if st else "\x1b[0m")
                    cur = st
                out.append(ch)
        out.append("\x1b[0m")
        return "".join(out)


# ---------------------------------------------------------------- screen pieces
class Ui:
    def __init__(self, cv, st, colours):
        self.cv, self.st = cv, st
        self.chrome = st["chrome"]
        self.colours = None if st["notint"] else colours
        self.tint = mix(self.colours, 0.08)
        self.strong = mix(self.colours, 0.22)

    def frame(self, x, y, w, h, color, title=None, heavy=False):
        cv = self.cv
        cv.fill(x, y, w, h)
        if self.chrome:
            b = sgr(color, bold=heavy)
            tl, tr, bl, br, hz, vt = ("┏", "┓", "┗", "┛", "━", "┃") if heavy else ("╭", "╮", "╰", "╯", "─", "│")
            cv.put(x, y, tl + hz * (w - 2) + tr, b)
            for yy in range(y + 1, y + h - 1):
                cv.put(x, yy, vt, b)
                cv.put(x + w - 1, yy, vt, b)
            cv.put(x, y + h - 1, bl + hz * (w - 2) + br, b)
            if title:
                cv.put(x + 2, y, cut(title, w - 4), sgr(color, bold=True))
            return x + 1, y + 1, w - 2, h - 2
        return x, y, w, h

    def finish(self, x, y, w, h):
        """Chrome off: tint the drawer, or draw its fallback edge."""
        if self.chrome:
            return
        if self.tint:
            self.cv.under(x, y, w, h, self.tint)
        else:
            for yy in range(y, y + h):
                self.cv.put(x + w - 1, yy, "│", MUTED)


def status_drawer(ui, W, sel, hint):
    """The status drawer (chrome on) or status bar (chrome off)."""
    cv = ui.cv
    s = SESSIONS[sel]
    color = ink(s["color"]) if s["color"] else "bright-black"
    hint_text, hint_style = hint
    if ui.chrome:
        ui.frame(0, 0, W, 3, color)
        lab = " " + (s["machine"] + ": " if s["machine"] else "") + label(s) + " "
        cv.put(2, 0, cut(lab, W - width(hint_text) - 6), sgr(ink(s["color"]), bold=True))
        cv.put(W - width(hint_text) - 2, 0, hint_text, hint_style)
        row, x = 1, 2
    else:
        cv.fill(0, 0, W, 1)
        row, x = 0, 1
        lab = (s["machine"] + ": " if s["machine"] else "") + label(s)
        x = cv.put(x, 0, cut(lab, 28), sgr(ink(s["color"]), bold=True)) + 2
        cv.put(W - width(hint_text) - 1, 0, hint_text, hint_style)
    x = cv.put(x, row, padded(s["status"]), state_sgr(s["status"])) + 3
    x = cv.put(x, row, "Controlling", "") + 3
    cv.put(x, row, "Direct", sgr("cyan"))
    if not ui.chrome:
        if ui.tint:
            cv.under(0, 0, W, 1, ui.tint)
        else:
            cv.add(0, 0, W, 1, REV)
    return 3 if ui.chrome else 1


def session_area(ui, x, y, w, h, dim=False):
    cv = ui.cv
    for i in range(h):
        line = SESSION_TEXT[i] if i < len(SESSION_TEXT) else "~"
        cv.put(x, y + i, cut(line, w), sgr("blue") if line == "~" else "")
    cv.put(x, y + h - 1, cut('"notes.txt" 8L, 214B', w).ljust(w), "")
    if dim:
        cv.add(x, y, w, h, "2")


def overlay_line(ui, x, y, w, text):
    """A line over the session, as the web view's 'Keys go to the panel'."""
    t = cut(text, w - 2)
    ui.cv.put(x + (w - width(t)) // 2, y, t, sgr("default", inverted=True, extra="1"))


# ---------------------------------------------------------------- row building
# A row is a list of lines; a line is (segments, fill, highlightable).
# A segment is (col, text, style); col < 0 counts from the right edge.

def status_and_machine(s, tw):
    """Label left, machine right with one space before the edge (today's rule)."""
    lab = padded(s["status"])
    machine = s["machine"] or ""
    room = tw - width(lab) - 1
    if machine and room < width(machine):
        machine = cut(machine, room) if room >= 2 else ""
    lab = cut(lab, tw - (width(machine) + 1 if machine else 0))
    return lab, machine


def rows_a(st, tw):
    """Today: status, name (when named), title, separator; highlight reverses all."""
    out = []
    for n, s in enumerate(SESSIONS):
        hl = n == st["hi"]  # today the highlight stays when focus leaves
        mark = n == st["sel"]
        lines = []
        lab, machine = status_and_machine(s, tw - 2)
        segs = [(1, lab, state_sgr(s["status"]))]
        if machine:
            segs.append((-1 - width(machine), machine, REV if hl else ""))
        lines.append(segs)
        if s["name"]:
            lines.append([(1, cut(s["name"], tw - 1), sgr(ink(s["color"]), bold=True, inverted=hl))])
        lines.append([(1, cut(s["title"], tw - 1), sgr("default", bold=mark, inverted=hl))])
        row = []
        for segs in lines:
            if mark:
                segs = [(0, "▌", sgr(ink(s["color"]) if s["color"] else "magenta", inverted=hl))] + segs
            row.append((segs, REV if hl else None))
        row.append(([(0, "─" * tw, MUTED + (";7" if hl else ""))], None))
        out.append(row)
    return out


def rows_b(st, tw):
    """The web view's row: two lines, one height; colour edge on the right."""
    out = []
    for n, s in enumerate(SESSIONS):
        hl = st["focus"] and n == st["hi"]
        mark = n == st["sel"]
        colour = ink(s["color"]) if s["color"] else None
        r = REV if hl else None
        inner = tw - 3  # left marker col, text, one space, right edge col
        lab = padded(s["status"])
        first = s["name"] or s["title"]
        l1 = cut(first, max(1, inner - width(lab) - 1))
        l1_style = sgr("default", bold=True, inverted=hl) if s["name"] else sgr("default", bold=mark, inverted=hl)
        line1 = [(1, l1, l1_style), (-2 - width(lab), lab, state_sgr(s["status"]))]
        line2 = []
        machine = s["machine"] or ""
        title2 = s["title"] if s["name"] else ""
        if machine:
            m = cut(machine, max(0, inner - (width(title2) + 1 if title2 else 0)))
            if width(m) < 4:
                m = cut(machine, min(width(machine), inner // 2))
            line2.append((-2 - width(m), m, sgr("bright-black", inverted=hl)))
            title2 = cut(title2, inner - width(m) - 1) if title2 else ""
        else:
            title2 = cut(title2, inner)
        if title2:
            line2.insert(0, (1, title2, sgr("default", bold=mark, inverted=hl)))
        row = []
        for segs in (line1, line2):
            segs = list(segs)
            if colour:
                segs.append((-1, "▐", sgr(colour)))
            if mark:
                segs.insert(0, (0, "▌", sgr(colour or "magenta")))
            row.append((segs, r))
        row.append(([(0, "─" * tw, MUTED)], None))
        out.append(row)
    return out


def rows_c(st, tw, ui):
    """Coloured gutter, name in colour, no separators, highlight as a fill."""
    out = []
    fill = bg_sgr(ui.strong) if ui.strong else REV
    for n, s in enumerate(SESSIONS):
        hl = st["focus"] and n == st["hi"]
        mark = n == st["sel"]
        colour = ink(s["color"]) if s["color"] else None
        hx = (";" + fill) if hl else ""
        inner = tw - 2
        lab = padded(s["status"])
        first = s["name"] or s["title"]
        l1 = cut(first, max(1, inner - width(lab) - 2))
        line1 = [(2, l1, sgr(colour or "default", bold=bool(s["name"]) or mark) + hx),
                 (-1 - width(lab), lab, state_sgr(s["status"]))]
        line2 = []
        machine = s["machine"] or ""
        title2 = s["title"] if s["name"] else ""
        if machine:
            m = cut(machine, max(4, inner - (width(title2) + 1 if title2 else 0)))
            line2.append((-1 - width(m), m, sgr("bright-black") + hx))
            title2 = cut(title2, inner - width(m) - 2) if title2 else ""
        else:
            title2 = cut(title2, inner - 1)
        if title2:
            line2.insert(0, (2, title2, sgr("default", bold=mark) + hx))
        bar = "█" if mark else "▌"
        row = []
        for segs in (line1, line2):
            segs = list(segs)
            if colour or mark:
                segs.insert(0, (0, bar, sgr(colour or "bright-black")))
            row.append((segs, fill if hl else None))
        out.append(row)
    return out


def rows_d(st, tw):
    """One line per row: colour bar, status mark, name or title, machine."""
    out = []
    for n, s in enumerate(SESSIONS):
        hl = st["focus"] and n == st["hi"]
        mark = n == st["sel"]
        colour = ink(s["color"]) if s["color"] else None
        ch, c, b, i = MARK[s["status"]]
        hx = ";7" if hl else ""
        text = label(s)
        machine = s["machine"] or ""
        avail = tw - 5
        m = ""
        if machine and avail - width(text) - 1 >= 4:
            m = cut(machine, avail - width(text) - 1)
        elif machine:
            m = cut(machine, max(4, avail // 3))
        t = cut(text, avail - (width(m) + 1 if m else 0))
        segs = [(2, ch, sgr(c, b, i)),
                (4, t, sgr("default", bold=mark) + hx)]
        if m:
            segs.append((-1 - width(m), m, sgr("bright-black") + hx))
        if colour or mark:
            segs.insert(0, (0, "█" if mark else "▌", sgr(colour or "bright-black")))
        out.append([(segs, REV if hl else None)])
    return out


VARIANTS = {
    "A": ("Today, as built", rows_a),
    "B": ("Web view row: edge on the right, cue over the session", rows_b),
    "C": ("Coloured gutter, fill highlight, cue in the frame", rows_c),
    "D": ("One line per row, status mark, dimmed session", rows_d),
    "E": ("The owner's mockup: the web view's look", None),
}
ORDER = list(VARIANTS)


def paint_rows(ui, rows, ix, iy, iw, ih, st):
    """Paint the rows, scrolled so the highlighted (or selected) row shows."""
    cv = ui.cv
    target = st["hi"] if st["focus"] else st["sel"]
    starts, n = [], 0
    for r in rows:
        starts.append(n)
        n += len(r)
    top = st.setdefault("scroll", 0)
    t0, t1 = starts[target], starts[target] + len(rows[target])
    if t0 < top:
        top = t0
    if t1 > top + ih:
        top = t1 - ih
    st["scroll"] = max(0, top)
    y = iy - st["scroll"]
    for r in rows:
        for segs, fill in r:
            if iy <= y < iy + ih:
                if fill:
                    cv.put(ix, y, " " * iw, fill)
                for col, text, style in segs:
                    x = ix + col if col >= 0 else ix + iw + col
                    cv.put(x, y, text, style)
            y += 1


def small_drawer(ui, top, H, dw, st):
    cv = ui.cv
    v = st["variant"]
    s = SESSIONS[st["sel"]]
    color = ink(s["color"]) if s["color"] else "bright-black"
    heavy = v == "C" and st["focus"]
    title = " sessions · Esc returns " if heavy else " sessions "
    ix, iy, iw, ih = ui.frame(0, top, dw, H - top, color, title, heavy=heavy)
    if not ui.chrome:
        iw -= 0 if ui.tint else 1  # the fallback edge takes the last column
        if v == "C" and st["focus"]:
            cv.put(ix, iy, cut(" Keys here · Esc returns", iw).ljust(iw), sgr("default", bold=True, inverted=True))
            iy, ih = iy + 1, ih - 1
    fn = VARIANTS[v][1]
    rows = fn(st, iw, ui) if fn is rows_c else fn(st, iw)
    paint_rows(ui, rows, ix, iy, iw, ih, st)
    ui.finish(0, top, dw, H - top)


def screen_small(ui, W, H, st):
    v = st["variant"]
    hint = (" Ctrl+P: commands ", "")
    if v == "D" and st["focus"]:
        hint = (" Keys: sessions · Esc: back ", sgr("yellow", bold=True))
    top = status_drawer(ui, W, st["sel"], hint)
    dw = max(8, min(W - 10, st["width"] or W * 20 // 100))
    sx = dw + (0 if ui.chrome or ui.tint else 0)
    session_area(ui, sx + 1, top, W - sx - 1, H - top, dim=(v == "D" and st["focus"]))
    small_drawer(ui, top, H, dw, st)
    if v == "B" and st["focus"]:
        overlay_line(ui, sx + 1, H - 3, W - sx - 1, " Keys go to the sessions drawer · Esc returns to the session ")
    return dw


# ---------------------------------------------------------------- E: the owner's mockup
PICK_ROW1 = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"]
PICK_ROW2 = ["bright-" + c for c in PICK_ROW1]
DRAWER_CUE = "Keys go to the sessions drawer · Esc returns to the session"


def frame_colour(s):
    return ink(s["color"]) if s["color"] else "bright-black"


def draw_content(cv, x, y, w, h, s):
    lines = s["lines"][-h:] if len(s["lines"]) > h else s["lines"]
    for i, line in enumerate(lines):
        text, style = line
        parts = text if isinstance(text, list) else [(text, style)]
        cx = x
        for t, st in parts:
            t = t[: max(0, x + w - cx)]
            cx = cv.put(cx, y + i, t, st)


def header_band(ui, W, dw, s, st):
    """One band: the drawer's heading, then the header beside it."""
    cv = ui.cv
    if st["drawer"]:
        cv.put(1, 0, "c2", "1")
        cv.put(dw - 4, 0, "⌕", "")
        cv.put(dw - 2, 0, "≪", "")
        hx = dw + 1
    else:
        hx = 1
    lab = (s["machine"] + ": " if s["machine"] and st["machine_in_header"] else "") + label(s)
    hint = "Ctrl+P: Commands"
    rest = width(pill(s["status"])) + 2 + len("Controlling") + 2 + len("Direct") + 2
    room = W - hx - width(hint) - 3 - rest
    x = cv.put(hx, 0, cut(lab, max(4, room)), sgr(ink(s["color"]), bold=True)) + 2
    x = cv.put(x, 0, pill(s["status"]), pill_sgr(s["status"], ui)) + 2
    x = cv.put(x, 0, "Controlling", "") + 2
    cv.put(x, 0, "Direct", sgr("cyan"))
    cv.put(W - width(hint) - 2, 0, hint, "")
    if not ui.chrome:
        if ui.tint:
            cv.under(0, 0, W, 1, ui.tint)
        else:
            cv.add(0, 0, W, 1, REV)


def drawer_rows(ui, dw, top, bottom, st):
    """The small drawer as the mockup draws it: three lines a row, a rule
    between rows, the selected row framed in its colour like a tab joined to
    the session's frame, the highlight only while the drawer has the keys."""
    cv = ui.cv
    pitch = 4
    ih = bottom - top
    target = st["hi"] if st["focus"] else st["sel"]
    scroll = st.get("escroll", 0)
    t0, t1 = target * pitch, target * pitch + 3
    if t0 < scroll:
        scroll = t0
    if t1 > scroll + ih:
        scroll = t1 - ih
    st["escroll"] = scroll = max(0, scroll)
    # the rule under the band, then one after each row
    cv.put(0, top - 1, "─" * dw, MUTED)
    for n, s in enumerate(SESSIONS):
        y = top + n * pitch - scroll
        if y + 3 >= top and y + 3 < bottom:
            cv.put(0, y + 3, "─" * dw, MUTED)
    for n, s in enumerate(SESSIONS):
        y = top + n * pitch - scroll
        if y + 3 < top or y >= bottom:
            continue
        sel = n == st["sel"]
        hl = st["focus"] and n == st["hi"]
        # text's first and last cell: a space inside the margin or the frame
        left, right = (2, dw - 3) if sel else (1, dw - 2)
        tw = right - left + 1
        fill = None
        if hl:
            # brighten: a lighter background, the characters keep their own
            # colours; only where 24-bit colour works and the host told us its
            # colours, else reverse video as today
            truecolor = os.environ.get("COLORTERM", "") in ("truecolor", "24bit")
            bright = st["hl"] == "tint" and ui.strong and truecolor
            fill = bg_sgr(ui.strong) if bright else REV
            for k in range(3):
                if top <= y + k < bottom:
                    cv.put(1, y + k, " " * (dw - 2), fill)
        hx = (";" + fill) if fill else ""
        lab = pill(s["status"])
        lw = width(lab)
        first = s["name"] or s["title"]
        first_style = sgr(ink(s["color"]) if st["name_colour"] else "default", bold=True)
        # line 1: name (or title) and the status at the right
        if top <= y < bottom:
            cv.put(left, y, cut(first, tw - lw - 1), first_style + hx)
            cv.put(right - lw + 1, y, lab, pill_sgr(s["status"], ui, bright=bool(fill) and fill != REV))
        # line 3: the title (named sessions) and the machine at the right
        if top <= y + 2 < bottom:
            machine = s["machine"] or ""
            title = s["title"] if s["name"] else ""
            if machine:
                m = cut(machine, max(4, tw - (width(title) + 1 if title else 0)))
                cv.put(right - width(m) + 1, y + 2, m, sgr("bright-black") + hx)
                title = cut(title, tw - width(m) - 1) if title else ""
            else:
                title = cut(title, tw)
            if title:
                cv.put(left, y + 2, title, sgr("default", bold=sel) + hx)
        if sel:
            c = frame_colour(s)
            fc = sgr(c)
            if top - 1 <= y - 1 < bottom:
                cv.put(0, y - 1, "▄" * dw, fc)
            if top <= y + 3 < bottom:
                cv.put(0, y + 3, "▀" * dw, fc)
            for k in range(3):
                if top <= y + k < bottom:
                    cv.put(0, y + k, "█", fc)
                    cv.put(dw - 1, y + k, "█", fc)
            if top <= y + 1 < bottom:
                cv.put(1, y + 1, "▶", fc + hx)
                cv.put(dw - 2, y + 1, "◀", fc + hx)
    if not ui.chrome:
        if ui.tint:
            cv.under(0, top - 1, dw, bottom - top + 1, ui.tint)


def annotations(ui, x, y, w, s):
    """The annotations editor under the session, as the mockup draws it."""
    cv = ui.cv
    cv.put(x, y, "Annotations", "1")
    cv.put(x + 13, y, cut(label(s), w - 13), sgr(ink(s["color"]), bold=True))
    nx = x + 21
    cv.put(x, y + 1, "Name", "")
    cv.put(nx, y + 1, "Note", "")
    cv.put(x, y + 2, "[ ", MUTED)
    cv.put(x + 2, y + 2, cut(s["name"] or "", 16), sgr(ink(s["color"]), bold=True))
    cv.put(x + 18, y + 2, " ]", MUTED)
    cv.put(x, y + 3, "Colour", "")
    cname = "none" if not s["color"] else s["color"].replace("-", " ")
    cv.put(x + 20 - width(cname), y + 3, cname, "")
    picks = [None] + PICK_ROW1
    for k, c in enumerate(picks):
        px = x + 1 + 2 * k
        cv.put(px, y + 4, "∅" if c is None else "█", "" if c is None else sgr(c))
        if c == s["color"]:
            cv.put(px - 1, y + 4, "[", "1")
            cv.put(px + 1, y + 4, "]", "1")
    for k, c in enumerate(PICK_ROW2):
        px = x + 3 + 2 * k
        cv.put(px, y + 5, "█", sgr(c))
        if c == s["color"]:
            cv.put(px - 1, y + 5, "[", "1")
            cv.put(px + 1, y + 5, "]", "1")
    nw = x + w - nx - 1  # the scroll bar takes the last cell
    note = s["note"].split("\n") if s["note"] else []
    for k, bar in enumerate("▲█▒▼"):
        cv.put(nx, y + 2 + k, "[ ", MUTED)
        cv.put(nx + 2, y + 2 + k, cut(note[k], nw - 4) if k < len(note) else "", "")
        cv.put(nx + nw - 2, y + 2 + k, " ]", MUTED)
        cv.put(nx + nw, y + 2 + k, bar, MUTED)


def screen_e(ui, W, H, st):
    cv = ui.cv
    s = SESSIONS[st["sel"]]
    dw = max(12, min(W - 10, st["ewidth"])) if st["drawer"] else 0
    header_band(ui, W, dw, s, st)
    ann_h = 6 if st["ann"] else 0
    bottom = H - ann_h - 1  # the session frame's bottom row
    c = frame_colour(s)
    fc = sgr(c)
    if ui.chrome:
        cv.put(dw, 1, "▄" * (W - dw), fc)
        cv.put(dw, bottom, "▀" * (W - dw), fc)
        for yy in range(2, bottom):
            cv.put(dw, yy, "█", fc)
            cv.put(W - 1, yy, "█", fc)
        sx, sy, sw, sh = dw + 2, 3, W - dw - 4, bottom - 4
    else:
        sx, sy, sw, sh = dw + 1, 1, W - dw - 1, H - ann_h - 1
    draw_content(cv, sx, sy, sw, sh, s)
    if st["drawer"]:
        drawer_rows(ui, dw, 2, H, st)
        if not ui.chrome and not ui.tint:
            for yy in range(1, H):
                if cv.cells[yy][dw - 1][0] == " ":
                    cv.put(dw - 1, yy, "│", MUTED)
    if st["ann"]:
        annotations(ui, dw + 2, H - ann_h, W - dw - 2, s)
    if st["focus"] and st["drawer"]:
        cue = " " + cut(DRAWER_CUE, W - dw - 6) + " "
        cx = dw + (W - dw - width(cue)) // 2
        if ui.chrome:
            cv.put(cx, bottom, cue, sgr(c, inverted=True))
        else:
            cv.put(cx, H - ann_h - 1, cue, sgr("default", bold=True, inverted=True))
    return dw


# ---------------------------------------------------------------- main loop
def main():
    if not sys.stdin.isatty():
        sys.exit("run this in a terminal")
    fd = sys.stdin.fileno()
    saved = termios.tcgetattr(fd)
    tty.setraw(fd)
    out = sys.stdout
    out.write("\x1b[?1049h\x1b[?25l")
    out.flush()
    colours = query_colours()
    st = {"variant": "E", "chrome": True, "notint": False, "sel": 0, "hi": 2,
          "focus": False, "width": None, "bar": True, "ewidth": 27, "ann": True,
          "drawer": True, "hl": "tint", "name_colour": True, "machine_in_header": False}

    def draw(*_):
        W, H = os.get_terminal_size()
        cv = Canvas(W, H)
        ui = Ui(cv, st, colours)
        dw = (screen_e if st["variant"] == "E" else screen_small)(ui, W, H, st)
        if st["bar"]:
            mode = "chrome on" if st["chrome"] else ("chrome off, tint" if ui.tint else "chrome off, no tint")
            focus = "keys: drawer" if st["focus"] else "keys: session"
            if st["variant"] == "E":
                tc = os.environ.get("COLORTERM", "") in ("truecolor", "24bit") and ui.strong
                focus += " · highlight " + ("brightened" if st["hl"] == "tint" and tc else "reversed")
            v = st["variant"]
            pill = (f" ◀ {v} {VARIANTS[v][0]} ▶  {mode} · {focus} · {dw} cells"
                    f"  ←→ variant  Tab focus  ↑↓ Enter Esc  c t a d f n +- h q ")
            pill = cut(pill, W)
            cv.put(max(0, (W - width(pill)) // 2), H - 1, pill, "1;97;45")
        out.write(cv.render())
        out.flush()

    signal.signal(signal.SIGWINCH, draw)
    try:
        draw()
        while True:
            key = os.read(fd, 16)
            if key in (b"q", b"\x03"):
                break
            W, _ = os.get_terminal_size()
            if key == b"\x1b[C":
                st["variant"] = ORDER[(ORDER.index(st["variant"]) + 1) % len(ORDER)]
            elif key == b"\x1b[D":
                st["variant"] = ORDER[(ORDER.index(st["variant"]) - 1) % len(ORDER)]
            elif key in (b"\x1b[A", b"\x1b[B"):
                if st["focus"]:
                    step = -1 if key == b"\x1b[A" else 1
                    st["hi"] = max(0, min(len(SESSIONS) - 1, st["hi"] + step))
            elif key in (b"\t", b"\x13"):
                if not st["drawer"]:
                    st["drawer"] = True
                if not st["focus"]:
                    st["hi"] = st["sel"]
                st["focus"] = not st["focus"]
            elif key == b"\r":
                if st["focus"]:
                    st["sel"] = st["hi"]
                    st["focus"] = False
            elif key == b"\x1b":
                st["focus"] = False
            elif key == b"c":
                st["chrome"] = not st["chrome"]
            elif key == b"t":
                st["notint"] = not st["notint"]
            elif key in (b"+", b"=") and st["variant"] == "E":
                st["ewidth"] = min(W - 10, st["ewidth"] + 1)
            elif key == b"-" and st["variant"] == "E":
                st["ewidth"] = max(12, st["ewidth"] - 1)
            elif key in (b"+", b"="):
                st["width"] = min(W - 10, (st["width"] or W * 20 // 100) + 1)
            elif key == b"-":
                st["width"] = max(8, (st["width"] or W * 20 // 100) - 1)
            elif key == b"a":
                st["ann"] = not st["ann"]
            elif key == b"d":
                st["drawer"] = not st["drawer"]
                st["focus"] = st["focus"] and st["drawer"]
            elif key == b"f":
                st["hl"] = "tint" if st["hl"] == "reverse" else "reverse"
            elif key == b"n":
                st["name_colour"] = not st["name_colour"]
            elif key == b"h":
                st["bar"] = not st["bar"]
            draw()
    finally:
        out.write("\x1b[0m\x1b[?25h\x1b[?1049l")
        out.flush()
        termios.tcsetattr(fd, termios.TCSADRAIN, saved)


if __name__ == "__main__":
    main()
