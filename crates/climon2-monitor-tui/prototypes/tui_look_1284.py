#!/usr/bin/env python3
"""PROTOTYPE, throw away. Not monitor code. Never merged.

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

Run:  python3 crates/climon2-monitor-tui/prototypes/tui_look_1284.py

Keys: Left/Right  variant            Tab   focus in / out of the drawer (Ctrl+S)
      Up/Down     move the highlight (focus in the drawer)
      Enter       switch to the highlighted row   Esc  focus back to the session
      c  chrome on/off   t  pretend the host gave no colour reply (no tint)
      + / -  drawer width   h  hide the bar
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


def padded(label):
    return f" {label} " if STATE[label][2] else label


def state_sgr(label):
    c, b, i = STATE[label]
    return sgr(c, b, i)


MUTED = sgr("bright-black")
REV = "7"

# ---------------------------------------------------------------- data
SESSIONS = [
    dict(name="api", title="vim notes.txt", status="Needs attention", color="cyan", machine=None),
    dict(name=None, title="make test", status="Failed (exit 2)", color=None, machine=None),
    dict(name="web", title="npm run dev", status="Running", color="magenta", machine="laptop"),
    dict(name=None, title="cargo build --release --workspace", status="Succeeded", color=None, machine=None),
    dict(name="ops", title="htop", status="Idle", color="black", machine="buildbox"),
    dict(name=None, title="ssh deploy@prod", status="Link lost", color=None, machine="buildbox"),
    dict(name="データベース", title="psql prod", status="Acknowledged", color="green", machine=None),
    dict(name=None, title="tail -f app.log", status="Disconnected", color=None, machine=None),
    dict(name="tests", title="pytest -x tests/integration/test_relay_failover.py", status="Starting",
         color="bright-yellow", machine="a-very-long-machine-name"),
    dict(name=None, title="watch -n1 df -h", status="Terminating", color="red", machine=None),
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
    os.write(sys.stdout.fileno(), b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b[c")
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
    if b"10" in found and b"11" in found:
        return found[b"10"], found[b"11"]
    return None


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
    st = {"variant": "A", "chrome": True, "notint": False, "sel": 0, "hi": 2,
          "focus": True, "width": None, "bar": True}

    def draw(*_):
        W, H = os.get_terminal_size()
        cv = Canvas(W, H)
        ui = Ui(cv, st, colours)
        dw = screen_small(ui, W, H, st)
        if st["bar"]:
            mode = "chrome on" if st["chrome"] else ("chrome off, tint" if ui.tint else "chrome off, no tint")
            focus = "keys: drawer" if st["focus"] else "keys: session"
            v = st["variant"]
            pill = (f" ◀ {v} {VARIANTS[v][0]} ▶  {mode} · {focus} · {dw} cells"
                    f"  ←→ variant  Tab focus  ↑↓ Enter Esc  c t +- h q ")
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
            elif key in (b"+", b"="):
                st["width"] = min(W - 10, (st["width"] or W * 20 // 100) + 1)
            elif key == b"-":
                st["width"] = max(8, (st["width"] or W * 20 // 100) - 1)
            elif key == b"h":
                st["bar"] = not st["bar"]
            draw()
    finally:
        out.write("\x1b[0m\x1b[?25h\x1b[?1049l")
        out.flush()
        termios.tcsetattr(fd, termios.TCSADRAIN, saved)


if __name__ == "__main__":
    main()
