#!/usr/bin/env python3
"""PROTOTYPE, throw away. Not monitor code.

Question (wayfinder #615): how does the redesigned TUI look on a real
terminal, in the decided colours, on a dark and a light theme?

Draws static screens of the decided design (docs/tui/, and the published
specs under docs/for-humans/behaviour/monitor/) straight into this terminal
with its own ANSI palette, so switching the terminal's theme shows the light
and dark result. Nothing is connected to a daemon; all data is made up.

Run:  python3 crates/climon2-monitor/prototypes/tui_look_prototype.py

Keys: Left/Right  previous/next screen     c  chrome on/off
      Up/Down     move highlight / cycle colour (annotations screen)
      f           focus the small drawer (first screen)
      h           hide/show the prototype bar        q  quit
"""
import os
import re
import select
import signal
import sys
import termios
import tty

# ---------------------------------------------------------------- colours
FG = {"default": "39", "red": "31", "green": "32", "yellow": "33", "blue": "34",
      "magenta": "35", "cyan": "36", "white": "37", "bright-black": "90",
      "bright-red": "91", "bright-green": "92", "bright-yellow": "93",
      "bright-blue": "94", "bright-magenta": "95", "bright-cyan": "96",
      "bright-white": "97"}

# (colour, bold, inverted) per state, from docs/tui/colours.md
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

PICKER = ["none", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
          "bright-red", "bright-green", "bright-yellow", "bright-blue",
          "bright-magenta", "bright-cyan", "bright-white"]


def sgr(color="default", bold=False, inverted=False):
    parts = [FG[color]]
    if bold:
        parts.append("1")
    if inverted:
        parts.append("7")
    return ";".join(parts)


def padded(label):
    """An inverted label gets one space each side (colours.md)."""
    return f" {label} " if STATE[label][2] else label


def state_sgr(label):
    c, b, i = STATE[label]
    return sgr(c, b, i)


MUTED = sgr("bright-black")  # lines only
TEXT = ""                     # readable secondary text: default foreground
HEAD = "1"                    # headings: bold

# ---------------------------------------------------------------- data
SESSIONS = [
    dict(name="api", title="vim notes.txt", status="Needs attention", color="cyan", machine="local"),
    dict(name=None, title="make test", status="Failed (exit 2)", color=None, machine="local"),
    dict(name="web", title="npm run dev", status="Running", color="magenta", machine="laptop"),
    dict(name=None, title="cargo build --release", status="Succeeded", color=None, machine="local"),
    dict(name=None, title="htop", status="Idle", color=None, machine="local"),
    dict(name=None, title="ssh deploy@prod", status="Link lost", color=None, machine="buildbox"),
    dict(name="db", title="psql prod", status="Acknowledged", color="green", machine="local"),
    dict(name=None, title="tail -f app.log", status="Disconnected", color=None, machine="local"),
    dict(name=None, title="pytest -x", status="Starting", color=None, machine="laptop"),
]
SELECTED = 0
NOTES = {"api": "Deploys from main.\nAsk Sam before killing it.",
         "web": "Front end dev server on :5173. Restart after changing vite.config.ts; hot reload misses it.",
         "db": ""}

SESSION_TEXT = [
    "  1 # Release notes",
    "  2 ",
    "  3 - Sessions drawer replaces the selector.",
    "  4 - Toasts move anywhere in the viewport.",
    "  5 - Annotations: name, colour and note.",
    "  6 ",
    "  7 TODO: ask Sam about the deploy window",
    "  8 ",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
    "~",
]


def label(s):
    return f"{s['name']} • {s['title']}" if s["name"] else s["title"]


# ---------------------------------------------------------------- terminal colours (for the tint)
def query_colours():
    """OSC 10/11, as the monitor would at start-up. Returns (fg, bg) or None."""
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
            n = len(h)
            chans.append(round(int(h, 16) * 255 / (16 ** n - 1)))
        found[m.group(1)] = tuple(chans)
    if b"10" in found and b"11" in found:
        return found[b"10"], found[b"11"]
    return None


def tint_from(colours):
    if not colours:
        return None
    fg, bg = colours
    return tuple(round(b + (f - b) * 0.08) for f, b in zip(fg, bg))


# ---------------------------------------------------------------- canvas
class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.cells = [[[" ", ""] for _ in range(w)] for _ in range(h)]

    def put(self, x, y, text, style=""):
        if not 0 <= y < self.h:
            return
        for i, ch in enumerate(text):
            if 0 <= x + i < self.w:
                self.cells[y][x + i] = [ch, style]

    def fill(self, x, y, w, h, style=""):
        for yy in range(y, y + h):
            self.put(x, yy, " " * w, style)

    def bg(self, x, y, w, h, rgb):
        """Lay the chrome-off tint under a region (keeps each cell's own style)."""
        tail = "48;2;%d;%d;%d" % rgb
        for yy in range(max(0, y), min(self.h, y + h)):
            for xx in range(max(0, x), min(self.w, x + w)):
                cell = self.cells[yy][xx]
                cell[1] = (cell[1] + ";" + tail) if cell[1] else tail

    def render(self):
        out = ["\x1b[H"]
        for y, row in enumerate(self.cells):
            out.append("\x1b[%d;1H\x1b[0m" % (y + 1))
            cur = None
            for ch, st in row:
                if st != cur:
                    out.append("\x1b[0;%sm" % st if st else "\x1b[0m")
                    cur = st
                out.append(ch)
        out.append("\x1b[0m")
        return "".join(out)


def cut(text, width):
    if width <= 0:
        return ""
    return text if len(text) <= width else text[: width - 1] + "…"


# ---------------------------------------------------------------- frame helpers
class Ui:
    def __init__(self, cv, chrome, tint):
        self.cv, self.chrome, self.tint = cv, chrome, tint

    def frame(self, x, y, w, h, border_color, title=None, title_color=None):
        """A drawer frame. Chrome on: rounded border. Chrome off: tint or edge."""
        cv = self.cv
        cv.fill(x, y, w, h)
        if self.chrome:
            b = sgr(border_color)
            cv.put(x, y, "╭" + "─" * (w - 2) + "╮", b)
            for yy in range(y + 1, y + h - 1):
                cv.put(x, yy, "│", b)
                cv.put(x + w - 1, yy, "│", b)
            cv.put(x, y + h - 1, "╰" + "─" * (w - 2) + "╯", b)
            if title:
                cv.put(x + 2, y, title, sgr(title_color or border_color, bold=True))
            return x + 1, y + 1, w - 2, h - 2
        return x, y, w, h

    def finish(self, x, y, w, h, edge=None):
        """Chrome off: tint the drawer, or draw its fallback edge."""
        if self.chrome:
            return
        if self.tint:
            self.cv.bg(x, y, w, h, self.tint)
        elif edge == "right":
            for yy in range(y, y + h):
                self.cv.put(x + w - 1, yy, "│", MUTED)
        elif edge == "top":
            self.cv.put(x, y, "─" * w, MUTED)


def status_drawer(ui, W, sel):
    cv = ui.cv
    s = SESSIONS[sel]
    color = s["color"] or "bright-black"
    hint = " Ctrl+P: commands "
    if ui.chrome:
        ui.frame(0, 0, W, 3, color)
        lab = " " + label(s) + " "
        cv.put(2, 0, "─", sgr(color))
        cv.put(2, 0, cut(lab, W - len(hint) - 6), sgr(s["color"] or "default", bold=True))
        cv.put(W - len(hint) - 2, 0, hint, TEXT)
        row, x0 = 1, 2
    else:
        cv.fill(0, 0, W, 1)
        row, x0 = 0, 1
        cv.put(x0, 0, cut(label(s), 24), sgr(s["color"] or "default", bold=True))
        x0 += 26
        cv.put(W - len(hint), 0, hint, TEXT)
    x = x0
    cv.put(x, row, padded(s["status"]), state_sgr(s["status"]))
    x += 18 + 3
    cv.put(x, row, "Controlling", sgr("default"))
    x += 15 + 3
    cv.put(x, row, "Direct", sgr("cyan"))
    x += 8 + 3
    if not ui.chrome:
        if ui.tint:
            cv.bg(0, 0, W, 1, ui.tint)
        else:
            for xx in range(W):
                cv.cells[0][xx][1] = (cv.cells[0][xx][1] + ";7") if cv.cells[0][xx][1] else "7"
    return 3 if ui.chrome else 1


def session_area(cv, x, y, w, h):
    for i in range(h):
        line = SESSION_TEXT[i] if i < len(SESSION_TEXT) else "~"
        st = sgr("blue") if line == "~" else ""
        cv.put(x, y + i, cut(line, w), st)
    # a vim status line at the bottom of the session
    cv.put(x, y + h - 1, '"notes.txt" 8L, 214B'.ljust(w)[:w], "")


def small_drawer(ui, top, H, width, sel, hi, focused):
    cv = ui.cv
    color = SESSIONS[sel]["color"] or "bright-black"
    ix, iy, iw, ih = ui.frame(0, top, width, H - top, color, " sessions ")
    y = iy
    for n, s in enumerate(SESSIONS):
        lines = [("status", s["status"])]
        if s["name"]:
            lines.append(("name", s["name"]))
        lines.append(("title", s["title"]))
        lines.append(("sep", ""))
        for kind, text in lines:
            if y >= iy + ih:
                break
            mark = n == sel and kind != "sep"
            hl = focused and n == hi and kind != "sep"
            tx = ix + 1
            tw = iw - 1
            if hl:
                cv.put(ix, y, " " * iw, "7")
            if kind == "name":
                cv.put(tx, y, cut(text, tw), sgr(s["color"] or "default", bold=True, inverted=hl))
            elif kind == "title":
                st = sgr(s["color"] or "default", bold=(n == sel), inverted=hl)
                cv.put(tx, y, cut(text, tw), st)
            elif kind == "status":
                c, b, i = STATE[text]
                machine = "" if s["machine"] == "local" else s["machine"]
                lab = padded(text)
                tw -= 1  # one space between the machine name and the border
                room = tw - len(lab) - 1  # at least one space between
                if machine and room < len(machine):
                    machine = cut(machine, room) if room >= 2 else ""
                lab = cut(lab, tw - (len(machine) + 1 if machine else 0))
                cv.put(tx, y, lab, state_sgr(text))
                if machine:
                    cv.put(tx + tw - len(machine), y, machine, "7" if hl else TEXT)
            else:
                cv.put(ix, y, "─" * iw, MUTED)
            if mark:
                cv.put(ix, y, "▌", sgr(s["color"] or "magenta", inverted=False) + (";7" if False else ""))
            y += 1
    ui.finish(0, top, width, H - top, edge="right")


def toast(ui, vx, vy, vw, vh, text_parts, border):
    cv = ui.cv
    text_len = sum(len(t) for t, _ in text_parts)
    w = min(text_len + 4, int(vw * 0.4))
    x = vx + vw - w - 2
    y = vy + vh - 3 - 1
    b = sgr(border)
    cv.fill(x, y, w, 3)
    cv.put(x, y, "┌" + "─" * (w - 2) + "┐", b)
    cv.put(x, y + 1, "│", b)
    cv.put(x + w - 1, y + 1, "│", b)
    cv.put(x, y + 2, "└" + "─" * (w - 2) + "┘", b)
    tx = x + 2
    for t, st in text_parts:
        cv.put(tx, y + 1, cut(t, x + w - 2 - tx), st)
        tx += len(t)


# ---------------------------------------------------------------- screens
def screen_small(ui, W, H, st):
    top = status_drawer(ui, W, SELECTED)
    dw = max(8, int(W * 0.2))
    session_area(ui.cv, dw + 1, top, W - dw - 1, H - top)
    small_drawer(ui, top, H, dw, SELECTED, st["hi"], st["focus"])
    toast(ui, dw, top, W - dw, H - top,
          [("laptop: ", TEXT), ("web", sgr("magenta", bold=True)), (" • npm run dev", "")], "yellow")
    return "Status drawer, small sessions drawer and a toast" + (" (drawer focused)" if st["focus"] else "")


def screen_large(ui, W, H, st):
    cv = ui.cv
    top = status_drawer(ui, W, SELECTED)
    dw = max(8, int(W * 0.2))
    session_area(cv, dw + 1, top, W - dw - 1, H - top)
    lw = max(dw, int(W * 0.8))
    color = SESSIONS[SELECTED]["color"] or "bright-black"
    ix, iy, iw, ih = ui.frame(0, top, lw, H - top, color, " sessions ")
    query = "n"
    cv.put(ix + 1, iy, "Search: " + query, "")
    cv.put(ix + 9 + len(query), iy, " ", "7")
    cv.put(ix, iy + 1, "─" * iw, MUTED)
    statw = max(len(padded(s["status"])) for s in SESSIONS) + 1
    split = iw >= 60
    lw_list = iw // 2 if split else iw
    machw = max(len(s["machine"]) for s in SESSIONS) + 1
    y = iy + 2
    for n, s in enumerate(SESSIONS):
        if y >= iy + ih - 2:
            break
        hi = n == st["hi"]
        cv.put(ix + 1, y, padded(s["status"]), state_sgr(s["status"]))
        cv.put(ix + 1 + statw, y, s["machine"].ljust(machw), "7" if hi else TEXT)
        lab = label(s)
        lab_w = lw_list - statw - machw - 1
        cv.put(ix + 1 + statw + machw, y,
               cut(lab, lab_w).ljust(lab_w),
               sgr(s["color"] or "default", bold=(n == SELECTED), inverted=hi))
        if n == SELECTED:
            cv.put(ix, y, "▌", sgr(s["color"] or "magenta"))
        y += 1
    if split:
        dx = ix + lw_list
        for yy in range(iy + 2, iy + ih - 2):
            cv.put(dx, yy, "│", MUTED)
        cv.put(dx, iy + 1, "┬", MUTED)
        h = SESSIONS[st["hi"]]
        px, pw = dx + 2, iw - lw_list - 3
        if h["name"]:
            cv.put(px, iy + 2, cut(h["name"], pw), sgr(h["color"] or "default", bold=True))
        else:
            cv.put(px, iy + 2, "Unnamed", "3")
        note = NOTES.get(h["name"] or "", "")
        lines = []
        for para in note.split("\n") if note else []:
            words, line = para.split(" "), ""
            for w in words:
                if len(line) + len(w) + (1 if line else 0) > pw:
                    lines.append(line); line = w
                else:
                    line = (line + " " + w) if line else w
            lines.append(line)
        if not lines:
            cv.put(px, iy + 4, "No note", "3")
        for k, ln in enumerate(lines[: ih - 7]):
            cv.put(px, iy + 4 + k, ln, "")
    cv.put(ix, iy + ih - 2, "─" * iw, MUTED)
    if split:
        cv.put(ix + lw_list, iy + ih - 2, "┴", MUTED)
    cv.put(ix + 1, iy + ih - 1, "Links: ", HEAD)
    cv.put(ix + 8, iy + ih - 1, "laptop linked", "")
    cv.put(ix + 23, iy + ih - 1, "buildbox", "")
    cv.put(ix + 32, iy + ih - 1, "Link lost", state_sgr("Link lost"))
    ui.finish(0, top, lw, H - top, edge="right")
    return "Large sessions drawer (search, columns, links strip)"


COMMANDS = [
    ("Command palette", "Ctrl+P", None),
    ("Rename session", "Ctrl+5 then r", None),
    ("Edit session note", "Ctrl+5 then n", None),
    ("Open sessions drawer", "Ctrl+S", None),
    ("Next session", "Alt+Down", None),
    ("Delete session", "Ctrl+5 then k", None),
    ("Toggle bell (on)", "", None),
    ("Monitor links", "Ctrl+5 then l", None),
    ("Hide all drawers", "Ctrl+5 then h", None),
    ("Take control", "t", "Already controlling"),
]


def screen_palette(ui, W, H, st):
    cv = ui.cv
    screen_small(ui, W, H, {"hi": 0, "focus": False})
    top = 3 if ui.chrome else 1
    pw = int(W * 0.6)
    ph = 2 + 1 + 1 + len(COMMANDS)
    px = (W - pw) // 2
    color = SESSIONS[SELECTED]["color"] or "bright-black"
    ix, iy, iw, ih = ui.frame(px, top, pw, ph, color, " commands ")
    q = "ne"
    cv.put(ix + 1, iy, "> " + q, "")
    cv.put(ix + 3 + len(q), iy, " ", "7")
    cv.put(ix, iy + 1, "─" * iw, MUTED)
    for n, (name, keys, why) in enumerate(COMMANDS):
        y = iy + 2 + n
        hi = n == st["hi"] % len(COMMANDS)
        base = "3" if why else ""
        if hi:
            cv.put(ix, y, " " * iw, "7")
        # mark the matched letters of the query in order
        qi = 0
        for i, ch in enumerate(name):
            matched = qi < len(q) and ch.lower() == q[qi]
            if matched:
                qi += 1
            style = sgr("yellow", bold=True) if matched and not why else base
            if hi:
                style = (style + ";7") if style else "7"
            cv.put(ix + 1 + i, y, ch, style)
        right = why if why else keys
        cv.put(ix + iw - len(right) - 1, y, right, ("3" if why else TEXT) + (";7" if hi else ""))
    ui.finish(px, top, pw, ph)
    return "Command palette (query 'ne', one unavailable entry)"


def screen_annotations(ui, W, H, st):
    cv = ui.cv
    screen_small(ui, W, H, {"hi": 0, "focus": False})
    s = SESSIONS[SELECTED]
    pick = PICKER[st["colour"] % len(PICKER)]
    border = "bright-black" if pick == "none" else pick
    note = ["Deploys from main.", "Ask Sam before killing it.", ""]
    h = 2 + 1 + 1 + 1 + len(note) + 1
    y0 = H - h
    ix, iy, iw, ih = ui.frame(0, y0, W, h, border, " annotations: " + label(s) + " ")
    cv.put(ix + 1, iy, "Name".ljust(7), TEXT)
    cv.put(ix + 8, iy, s["name"], sgr("default" if pick == "none" else pick, bold=True))
    cv.put(ix + 1, iy + 1, "Colour".ljust(7), TEXT)
    x = ix + 8
    for n, c in enumerate(PICKER):
        cur = PICKER[n] == pick
        if cur:
            cv.put(x, iy + 1, "[", "1")
        x += 1
        cv.put(x, iy + 1, "∅" if c == "none" else "█", sgr("default" if c == "none" else c))
        x += 1
        if cur:
            cv.put(x, iy + 1, "]", "1")
        x += 1
        if n == 7:
            x += 1
    cv.put(x + 1, iy + 1, pick, "")
    cv.put(ix, iy + 2, "─" * iw, MUTED)
    for n, line in enumerate(note):
        cv.put(ix + 1, iy + 3 + n, line, "")
    cv.put(ix + 1, iy + 3 + len(note), "Changed on another monitor", sgr("yellow"))
    ui.finish(0, y0, W, h, edge="top")
    return "Annotations drawer (Up/Down cycle the colour picker)"


BINDINGS = [
    ("Command palette", "Ctrl+P, Ctrl+5 then p", "Ctrl+5 then p, Ctrl+5 then Ctrl+P", "default", ""),
    ("Open sessions drawer", "Ctrl+S", "Ctrl+5 then Ctrl+S", "default", ""),
    ("Open sessions list", "Ctrl+Shift+S, Ctrl+5 then s", "Ctrl+5 then Ctrl+Shift+S, Ctrl+5 then s", "default", "k"),
    ("Next session", "Alt+Down, Ctrl+5 then Down", "Ctrl+5 then Alt+Down", "default", ""),
    ("Copy session clipboard", "Ctrl+Y", "Ctrl+5 then Ctrl+Y", "default", ""),
    ("Delete session", "Ctrl+W", "Ctrl+5 then Ctrl+W", "saved", "b"),
    ("Rename session", "Ctrl+5 then r", "Ctrl+5 then r", "default", ""),
    ("Hide all drawers", "Ctrl+5 then h", "Ctrl+5 then h", "settings", ""),
    ("Exit the monitor", "Ctrl+5 then x", "Ctrl+5 then x", "default", ""),
]


def screen_keys(ui, W, H, st):
    cv = ui.cv
    screen_small(ui, W, H, {"hi": 0, "focus": False})
    top = 3 if ui.chrome else 1
    kw = int(W * 0.8)
    kh = min(H - top - 1, 6 + len(BINDINGS))
    kx = (W - kw) // 2
    color = SESSIONS[SELECTED]["color"] or "bright-black"
    ix, iy, iw, ih = ui.frame(kx, top, kw, kh, color, " key bindings ")
    cv.put(ix + 1, iy, "Enhanced keys    Prefix: Ctrl+5", sgr("cyan"))
    c1 = max(len(b[0]) for b in BINDINGS) + 2
    src = 9
    c2 = (iw - 2 - c1 - src) // 2
    c3 = iw - 2 - c1 - src - c2
    cv.put(ix + 1, iy + 1, "Command".ljust(c1) + "Direct".ljust(c2) + "Prefixed".ljust(c3) + "Source", HEAD)
    cv.put(ix, iy + 2, "─" * iw, MUTED)
    hi = st["hi"] % len(BINDINGS)
    for n, (name, d, p, src, mark) in enumerate(BINDINGS):
        y = iy + 3 + n
        if y >= iy + ih - 1:
            break
        flag = {"k": " ⁺", "b": " ⁽ʷ⁾"}.get(mark, "")
        row = name.ljust(c1) + cut(d + flag, c2 - 1).ljust(c2) + cut(p, c3 - 1).ljust(c3) + src
        cv.put(ix + 1, y, cut(row, iw - 1).ljust(iw - 1), "7" if n == hi else "")
    reason = {"k": "⁺ needs the kitty keyboard protocol; Ctrl+5 then s works everywhere",
              "b": "⁽ʷ⁾ This key may not reach the web monitor"}.get(BINDINGS[hi][4], "Enter: change   Del: remove   r: reset   R: reset all")
    cv.put(ix + 1, iy + ih - 1, cut(reason, iw - 2), TEXT)
    ui.finish(kx, top, kw, kh)
    return "Key bindings screen"


SCREENS = [screen_small, screen_large, screen_palette, screen_annotations, screen_keys]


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
    tint = tint_from(colours)
    st = {"screen": 0, "chrome": True, "hi": 2, "focus": True, "colour": 6, "bar": True}

    def draw(*_):
        W, H = os.get_terminal_size()
        cv = Canvas(W, H)
        ui = Ui(cv, st["chrome"], tint)
        name = SCREENS[st["screen"]](ui, W, H, st)
        if st["bar"]:
            mode = "chrome on" if st["chrome"] else ("chrome off, tint" if tint else "chrome off, no tint (no colour reply)")
            pill = f" ◀ {st['screen'] + 1}/{len(SCREENS)} {name} ▶  [{mode}]  c chrome  h bar  q quit "
            pill = cut(pill, W)
            cv.put(max(0, (W - len(pill)) // 2), H - 1, pill, "1;97;45")
        out.write(cv.render())
        out.flush()

    signal.signal(signal.SIGWINCH, draw)
    try:
        draw()
        while True:
            key = os.read(fd, 16)
            if key in (b"q", b"\x03"):
                break
            if key == b"\x1b[C":
                st["screen"] = (st["screen"] + 1) % len(SCREENS)
            elif key == b"\x1b[D":
                st["screen"] = (st["screen"] - 1) % len(SCREENS)
            elif key in (b"\x1b[A", b"\x1b[B"):
                step = -1 if key == b"\x1b[A" else 1
                if SCREENS[st["screen"]] is screen_annotations:
                    st["colour"] = (st["colour"] + step) % len(PICKER)
                else:
                    st["hi"] = max(0, min(len(SESSIONS) - 1, st["hi"] + step))
            elif key == b"c":
                st["chrome"] = not st["chrome"]
            elif key == b"f":
                st["focus"] = not st["focus"]
            elif key == b"h":
                st["bar"] = not st["bar"]
            draw()
    finally:
        out.write("\x1b[0m\x1b[?25h\x1b[?1049l")
        out.flush()
        termios.tcsetattr(fd, termios.TCSADRAIN, saved)


if __name__ == "__main__":
    main()
