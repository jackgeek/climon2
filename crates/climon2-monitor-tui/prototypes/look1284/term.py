"""PROTOTYPE: cells, styles, cell widths and the host's colours."""
import os
import re
import select
import sys

FG = {"default": "39", "black": "30", "red": "31", "green": "32", "yellow": "33",
      "blue": "34", "magenta": "35", "cyan": "36", "white": "37",
      "bright-black": "90", "bright-red": "91", "bright-green": "92",
      "bright-yellow": "93", "bright-blue": "94", "bright-magenta": "95",
      "bright-cyan": "96", "bright-white": "97"}
COLOURS16 = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"]
BRIGHT16 = ["bright-" + c for c in COLOURS16]

REV = "7"
MUTED = "90"
BOLD = "1"
ITALIC = "3"

# What the host told us at start-up: fg, bg and palette entries (0..15).
HOST = {"fg": None, "bg": None, "palette": {}, "truecolor": False}


def sgr(color="default", bold=False, inverted=False, italic=False, extra=None):
    parts = [FG[color]]
    if bold:
        parts.append("1")
    if italic:
        parts.append("3")
    if inverted:
        parts.append("7")
    if extra:
        parts.append(extra)
    return ";".join(parts)


def bg_sgr(rgb):
    return "48;2;%d;%d;%d" % tuple(rgb)


def fg_sgr(rgb):
    return "38;2;%d;%d;%d" % tuple(rgb)


def mix(a, b, amount):
    """b moved `amount` of the way toward a."""
    return tuple(round(y + (x - y) * amount) for x, y in zip(a, b))


def ink(c):
    """A session colour as text: black reads as bright black (#1210)."""
    if c is None:
        return "default"
    return "bright-black" if c == "black" else c


# ---------------------------------------------------------------- cell width
def cw(ch):
    o = ord(ch)
    if o < 32:
        return 0
    if (0x1100 <= o <= 0x115F or 0x2E80 <= o <= 0xA4CF or 0xAC00 <= o <= 0xD7A3
            or 0xF900 <= o <= 0xFAFF or 0xFF00 <= o <= 0xFF60 or 0xFFE0 <= o <= 0xFFE6
            or 0x1F300 <= o <= 0x1FAFF):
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


def tail(text, w):
    """The last w cells of text (for a field scrolled to its cursor)."""
    out, n = "", 0
    for ch in reversed(text):
        if n + cw(ch) > w:
            break
        out = ch + out
        n += cw(ch)
    return out


def wrap(text, w):
    lines = []
    for para in text.split("\n"):
        line = ""
        for word in para.split(" "):
            cand = (line + " " + word) if line else word
            if width(cand) <= w:
                line = cand
            else:
                if line:
                    lines.append(line)
                while width(word) > w:
                    lines.append(word[:w])
                    word = word[w:]
                line = word
        lines.append(line)
    return lines


# ---------------------------------------------------------------- canvas
class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.cells = [[[" ", ""] for _ in range(w)] for _ in range(h)]
        self.cursor = None

    def put(self, x, y, text, style=""):
        if not 0 <= y < self.h:
            return x + width(text)
        for ch in text:
            n = cw(ch)
            if n == 0:
                continue
            if 0 <= x and x + n <= self.w:
                # a wide character half overwritten leaves a space
                if self.cells[y][x][0] == "" and x > 0:
                    self.cells[y][x - 1] = [" ", self.cells[y][x - 1][1]]
                self.cells[y][x] = [ch, style]
                if n == 2:
                    self.cells[y][x + 1] = ["", style]
                elif x + 1 < self.w and self.cells[y][x + 1][0] == "":
                    self.cells[y][x + 1] = [" ", style]
            x += n
        return x

    def fill(self, x, y, w, h, style=""):
        for yy in range(y, y + h):
            self.put(x, yy, " " * max(0, w), style)

    def under(self, x, y, w, h, rgb):
        """Lay a background under a region, where no background is set yet."""
        tail_ = bg_sgr(rgb)
        for yy in range(max(0, y), min(self.h, y + h)):
            for xx in range(max(0, x), min(self.w, x + w)):
                cell = self.cells[yy][xx]
                if "48;" not in cell[1] and "100" not in cell[1].split(";"):
                    cell[1] = (cell[1] + ";" + tail_) if cell[1] else tail_

    def add(self, x, y, w, h, attr):
        for yy in range(max(0, y), min(self.h, y + h)):
            for xx in range(max(0, x), min(self.w, x + w)):
                cell = self.cells[yy][xx]
                cell[1] = (cell[1] + ";" + attr) if cell[1] else attr

    def text(self):
        return ["".join(c[0] for c in row) for row in self.cells]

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


# ---------------------------------------------------------------- eighth-block scroll bar
LOWER = " ▁▂▃▄▅▆▇█"


def scrollbar(cv, x, y, h, total, visible, offset):
    """A scroll bar whose thumb ends land on eighths of a cell (owner, 2026-12-17).

    Track: a quiet colour (an RGB mix where the host gave its colours, else
    bright black); thumb: the default foreground, at least one cell tall.
    A cell holding the thumb's top end is a lower block in the thumb colour
    on the track; one holding its bottom end is the complementary lower block
    in the track colour on the thumb, drawn in reverse video so the default
    foreground can be the background."""
    if h <= 0:
        return
    if total <= visible:  # nothing to scroll: the quiet track alone
        st = fg_sgr(mix(HOST["fg"], HOST["bg"], 0.22)) if HOST["fg"] and HOST["bg"] and HOST["truecolor"] else "90"
        for i in range(h):
            cv.put(x, y + i, "█", st)
        return
    E = 8 * h
    L = max(8, round(E * visible / total))
    L = min(L, E)
    span = max(1, total - visible)
    T = round((E - L) * min(1, max(0, offset / span)))
    if HOST["fg"] and HOST["bg"] and HOST["truecolor"]:
        track = mix(HOST["fg"], HOST["bg"], 0.22)
        thumb = HOST["fg"]
        full = fg_sgr(thumb)
        empty = fg_sgr(track)
        top_end = fg_sgr(thumb) + ";" + bg_sgr(track)
        bottom_end = fg_sgr(track) + ";" + bg_sgr(thumb)
    else:
        full, empty = "39", "90"
        top_end = "39;100"           # thumb ink on the bright black track
        bottom_end = "39;100;7"      # reversed: ink = track, background = thumb
    for i in range(h):
        a, b = 8 * i, 8 * i + 8
        lo, hi = max(a, T), min(b, T + L)
        k = max(0, hi - lo)  # eighths of this cell inside the thumb
        if k == 0:
            cv.put(x, y + i, "█", empty)
        elif k == 8:
            cv.put(x, y + i, "█", full)
        elif lo > a:  # the thumb starts inside this cell: its lower k eighths
            cv.put(x, y + i, LOWER[k], top_end)
        else:  # the thumb ends inside this cell: its upper k eighths
            cv.put(x, y + i, LOWER[8 - k], bottom_end)


# ---------------------------------------------------------------- host colours
def query_colours(fd_in, fd_out):
    """OSC 10/11 and the 16 palette entries, as the monitor queries at start."""
    q = b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\" + b"".join(b"\x1b]4;%d;?\x1b\\" % i for i in range(16)) + b"\x1b[c"
    os.write(fd_out, q)
    buf = b""
    while True:
        r, _, _ = select.select([fd_in], [], [], 1.0)
        if not r:
            break
        buf += os.read(fd_in, 8192)
        if re.search(rb"\x1b\[\?[\d;]*c", buf):
            break

    def rgb(parts):
        return tuple(round(int(h, 16) * 255 / (16 ** len(h) - 1)) for h in parts)

    for m in re.finditer(rb"\x1b\](1[01]);rgb:([0-9a-fA-F]+)/([0-9a-fA-F]+)/([0-9a-fA-F]+)", buf):
        HOST["fg" if m.group(1) == b"10" else "bg"] = rgb(m.groups()[1:])
    for m in re.finditer(rb"\x1b\]4;(\d+);rgb:([0-9a-fA-F]+)/([0-9a-fA-F]+)/([0-9a-fA-F]+)", buf):
        HOST["palette"][int(m.group(1))] = rgb(m.groups()[1:])
    HOST["truecolor"] = os.environ.get("COLORTERM", "") in ("truecolor", "24bit")


def palette_rgb(name):
    idx = {c: i for i, c in enumerate(COLOURS16)}
    idx.update({c: i + 8 for i, c in enumerate(BRIGHT16)})
    return HOST["palette"].get(idx.get(name, -1))


# ---------------------------------------------------------------- the backdrop behind a dialog
# xterm's defaults, for a palette entry the host did not report
XTERM16 = [(0, 0, 0), (205, 0, 0), (0, 205, 0), (205, 205, 0), (0, 0, 238), (205, 0, 205), (0, 205, 205),
           (229, 229, 229), (127, 127, 127), (255, 0, 0), (0, 255, 0), (255, 255, 0), (92, 92, 255),
           (255, 0, 255), (0, 255, 255), (255, 255, 255)]
KEEP = {"1", "2", "3", "4", "5", "8", "9"}


def entry(i):
    return HOST["palette"].get(i) or XTERM16[i]


def resolve(style):
    """A cell's style as the host would draw it: (fg, bg, kept attributes)."""
    fg, bg, rev, keep = HOST["fg"], HOST["bg"], False, []
    p = style.split(";") if style else []
    i = 0
    while i < len(p):
        t = p[i]
        if t in ("38", "48") and i + 1 < len(p) and p[i + 1] == "2":
            rgb = tuple(int(v) for v in p[i + 2:i + 5])
            if t == "38":
                fg = rgb
            else:
                bg = rgb
            i += 5
            continue
        if t in ("38", "48") and i + 1 < len(p) and p[i + 1] == "5":
            n = int(p[i + 2])
            rgb = entry(n) if n < 16 else HOST["fg"]
            fg, bg = (rgb, bg) if t == "38" else (fg, rgb)
            i += 3
            continue
        n = int(t) if t.isdigit() else -1
        if n == 0:
            fg, bg, rev, keep = HOST["fg"], HOST["bg"], False, []
        elif n == 7:
            rev = True
        elif 30 <= n <= 37:
            fg = entry(n - 30)
        elif 90 <= n <= 97:
            fg = entry(n - 90 + 8)
        elif n == 39:
            fg = HOST["fg"]
        elif 40 <= n <= 47:
            bg = entry(n - 40)
        elif 100 <= n <= 107:
            bg = entry(n - 100 + 8)
        elif n == 49:
            bg = HOST["bg"]
        elif t in KEEP:
            keep.append(t)
        i += 1
    if rev:
        fg, bg = bg, fg
    return fg, bg, keep


def backdrop(cv, amount):
    """Darken every cell already drawn, as the web view's backdrop of black
    at `amount` opacity does: each cell's colours, worked out as the host
    would draw them, moved `amount` of the way to black."""
    k = 1 - amount
    for row in cv.cells:
        for cell in row:
            fg, bg, keep = resolve(cell[1])
            fg = tuple(round(c * k) for c in fg)
            bg = tuple(round(c * k) for c in bg)
            cell[1] = ";".join(keep + [fg_sgr(fg), bg_sgr(bg)])
