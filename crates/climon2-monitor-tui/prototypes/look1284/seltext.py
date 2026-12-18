"""PROTOTYPE: selecting text in the session with the mouse (#1298).

The selection is tied to the session's lines (history and screen, by line
index), not to screen cells, so it survives scrolling and can span history
and the live screen. A point is (line, column).

Owner's decisions of 2026-12-18 (round 1 of #1298):
- only while the session's program takes no mouse; no modifier over one that does
- a plain drag selects a run of text, Alt-drag a rectangle (fixed by the press)
- double-click a word, triple-click the logical line; a drag after either
  extends by words or by lines
- soft-wrapped rows are joined when copied; trailing spaces go only at real line ends
- a drag held past the top or bottom edge scrolls history (normal screen only)
- ends on a key that reaches the session, any left click, switching session,
  a resize, a copy, the program rewriting a selected cell or its lines leaving
  history; the wheel, command keys and output that only scrolls keep it
- a right-click without a selection does nothing; `Copy selection` in the palette
- drawn with the highlight's fill

Round 2 and snapshot mode (owner, 2026-12-18): the copy shows the copy
command's notice, not a toast; a press on the session while the drawer has
the keys moves them and selects. Snapshot mode freezes the whole screen and
selects on that picture: see the bottom of this file.
"""
import base64

from .term import cw

WORD = set("-_./~:@%+=#?&")
LARGEST = 65536
MULTI = 0.4      # seconds between clicks that count as a double or triple click
EDGE_TICK = 0.06  # one row of history per tick while a drag is held past an edge

# characters that draw nothing but change what a paste does: never copied
INVISIBLE = set(chr(c) for c in list(range(0x200B, 0x2010)) + list(range(0x202A, 0x202F))
                + list(range(0x2066, 0x206A)) + [0xFEFF, 0x00AD])


def shows_lines(s):
    """The session shows terminal content to select: controlled here, or
    read-only history."""
    return bool(s) and not s.acquiring and (
        (s.kind == "shell" and s.ctl == "here") or s.kind in ("final", "down"))


def view_start(s, sh):
    """The first line on screen: as session_body draws it."""
    end = len(s.lines) - (0 if s.alt else s.scroll)
    return max(0, end - sh)


def line_cells(s, li, sw):
    """A line as cells [(ch, style)], a wide character's second half as
    ("", style), cut to the session's width. The last line carries what is
    typed at the prompt."""
    if li < 0 or li >= len(s.lines):
        return []
    out = []
    parts = list(s.lines[li])
    if li == len(s.lines) - 1 and s.takes_input() and s.input:
        parts.append((s.input, ""))
    for t, st in parts:
        for ch in t:
            w = cw(ch)
            if w == 0:
                if out:
                    continue
                w = 1
            if len(out) + w > sw:
                return out
            out.append((ch, st))
            if w == 2:
                out.append(("", st))
    return out


def is_word(ch):
    return ch.isalnum() or ch in WORD


def _cell(s, li, ci, sw):
    c = line_cells(s, li, sw)
    if ci < len(c):
        ch = c[ci][0]
        if ch == "" and ci > 0:
            ch = c[ci - 1][0]
        return ch
    return " "


def row_end(s, li, sw):
    """The last column a soft-wrapped row reaches. The model is never
    reflowed: a row wrapped at an older, narrower width stays as it was."""
    return max(0, len(line_cells(s, li, sw)) - 1)


def word_span(s, li, ci, sw):
    """The word under (li, ci), across soft wraps; a single cell if there is none."""
    if not is_word(_cell(s, li, ci, sw)):
        return (li, ci), (li, ci)
    a = (li, ci)
    while True:
        l, c = a
        if c > 0 and is_word(_cell(s, l, c - 1, sw)):
            a = (l, c - 1)
        elif c == 0 and (l - 1) in s.wrapped and is_word(_cell(s, l - 1, row_end(s, l - 1, sw), sw)):
            a = (l - 1, row_end(s, l - 1, sw))
        else:
            break
    b = (li, ci)
    while True:
        l, c = b
        end = row_end(s, l, sw) if l in s.wrapped else sw - 1
        if c < end and is_word(_cell(s, l, c + 1, sw)):
            b = (l, c + 1)
        elif c >= end and l in s.wrapped and l + 1 < len(s.lines) and is_word(_cell(s, l + 1, 0, sw)):
            b = (l + 1, 0)
        else:
            break
    return a, b


def line_span(s, li, sw):
    """The logical line through li: every row it soft-wrapped onto."""
    lo = li
    while lo - 1 >= 0 and (lo - 1) in s.wrapped:
        lo -= 1
    hi = li
    while hi in s.wrapped and hi + 1 < len(s.lines):
        hi += 1
    return (lo, 0), (hi, sw - 1)


def ends(st, s):
    """The selection's two ends, in reading order, by its unit."""
    sw = st["rect"][2]
    p = st["p"]
    a0, a1 = st["as"], st["ae"]
    if st["unit"] == "char":
        a, b = a0, p
    else:
        ps, pe = word_span(s, p[0], p[1], sw) if st["unit"] == "word" else line_span(s, p[0], sw)
        if p < a0:
            a, b = ps, a1
        elif p > a1:
            a, b = a0, pe
        else:
            a, b = a0, a1
    return (a, b) if a <= b else (b, a)


def rows(st, s):
    """The selected cells, line by line: (line, c0, c1)."""
    sw = st["rect"][2]
    a, b = ends(st, s)
    out = []
    if st["mode"] == "rect":
        c0, c1 = sorted([st["as"][1] if st["unit"] == "char" else a[1], st["p"][1] if st["unit"] == "char" else b[1]])
        for li in range(a[0], b[0] + 1):
            out.append((li, c0, c1))
        return out
    for li in range(a[0], b[0] + 1):
        out.append((li, a[1] if li == a[0] else 0, b[1] if li == b[0] else sw - 1))
    return out


def signature(st, s):
    sw = st["rect"][2]
    return tuple(tuple(line_cells(s, li, sw)[c0:c1 + 1]) for li, c0, c1 in rows(st, s))


def text(st, s):
    """What is copied: what is shown. A concealed cell as a space, characters
    that draw nothing left out; soft-wrapped rows joined (run mode); trailing
    spaces trimmed only at real line ends."""
    sw = st["rect"][2]
    rs = rows(st, s)
    out = ""
    for n, (li, c0, c1) in enumerate(rs):
        t = ""
        for ch, style in line_cells(s, li, sw)[c0:c1 + 1]:
            if ch == "":
                continue  # the second half of a wide character
            if ch in INVISIBLE:
                continue
            if "8" in style.split(";"):
                ch = " "  # concealed: as shown
            t += ch
        last = n == len(rs) - 1
        if st["mode"] == "run" and li in s.wrapped and not last:
            out += t  # the program's line went on: no line break here
        else:
            out += t.rstrip(" ") + ("" if last else "\n")
    return out


def valid(app, L=None):
    """Whether the selection still stands; ends it if not."""
    st = app.sel_text
    if not st:
        return False
    s = app.cur()
    rect = tuple(L["session"]) if L else st["rect"]
    if (not s or st["sid"] != s.sid or st["rect"] != rect or not shows_lines(s)
            or (s.takes_mouse and not st["drag"])):
        app.sel_text = None
        return False
    rs = rows(st, s)
    if not rs or rs[-1][0] >= len(s.lines) or rs[0][0] < 0:
        app.sel_text = None  # its lines left history
        return False
    sig = signature(st, s)
    if st["drag"] or st["sig"] is None:
        st["sig"] = sig
    elif st["sig"] != sig:
        # the program rewrote a selected cell: it no longer shows what was
        # selected, so it ends rather than copy something else
        app.sel_text = None
        return False
    return True


def copy(app):
    """Write the selection to the host's clipboard (one OSC 52) and end it."""
    if not valid(app):
        return
    st, s = app.sel_text, app.cur()
    t = text(st, s)
    data = t.encode("utf-8")
    app.sel_text = None
    if len(data) > LARGEST:
        app.notify("Selection too large to copy (over 64 KiB)")
    elif data:
        app.clip_out = base64.b64encode(data).decode()
        app.notify("Sent to your terminal's clipboard")  # Q9: the copy command's notice


def draw(ui, L):
    app, cv = ui.app, ui.cv
    if not valid(app, L):
        return
    st, s = app.sel_text, app.cur()
    sx, sy, sw, sh = st["rect"]
    start = view_start(s, sh)
    fill = ui.hl_fill()
    for li, c0, c1 in rows(st, s):
        y = sy + li - start
        if not (sy <= y < sy + sh):
            continue
        for x in range(sx + c0, min(sx + sw, sx + c1 + 1)):
            cell = cv.cells[y][x]
            cell[1] = (cell[1] + ";" + fill) if cell[1] else fill


# ---------------------------------------------------------------- the mouse
def _point(app, st, x, y):
    s = app.cur()
    sx, sy, sw, sh = st["rect"]
    x = max(sx, min(sx + sw - 1, x))
    y = max(sy, min(sy + sh - 1, y))
    li = view_start(s, sh) + (y - sy)
    li = max(0, min(len(s.lines) - 1, li))
    return (li, x - sx)


def _edge(app, st, y):
    """-1 held above the top edge, +1 below the bottom, else 0. A row the
    host cannot report past (the screen's first or last) counts as past."""
    sx, sy, sw, sh = st["rect"]
    H = app.size()[1]
    if y < sy or (sy == 0 and y <= 0):
        return -1
    if y >= sy + sh or (sy + sh >= H and y >= H - 1):
        return 1
    return 0


def _edge_step(app, st):
    if app.sel_text is not st or not st["drag"] or not st["edge"]:
        st["ticking"] = False
        return
    s = app.cur()
    sh = st["rect"][3]
    if s and not s.alt:
        top = max(0, len(s.lines) - sh)
        s.scroll = max(0, min(top, s.scroll - st["edge"]))
        st["p"] = _point(app, st, st["px"], st["py"])
    app.later(EDGE_TICK, lambda: _edge_step(app, st))


def mouse(app, b, x, y, pressed, act, m, hits):
    """Returns True when the report was the selection's."""
    st = app.sel_text
    btn, alt, motion, wheel = b & 3, bool(b & 8), bool(b & 32), bool(b & 64)
    if st and st.get("drag"):
        if wheel:
            return False
        if motion and pressed:
            st["px"], st["py"] = x, y
            st["p"] = _point(app, st, x, y)
            st["edge"] = 0 if app.cur().alt else _edge(app, st, y)
            if st["edge"] and not st.get("ticking"):
                st["ticking"] = True
                app.later(EDGE_TICK, lambda: _edge_step(app, st))
        elif not pressed:
            st["drag"] = False
            st["edge"] = 0
            if st["unit"] == "char" and st["p"] == st["as"]:
                app.sel_text = None  # a plain click selects nothing
        return True
    if wheel or motion:
        return False
    s = app.cur()
    # Q11 (owner, 2026-12-18): a press on the session while the drawer has
    # the keys gives them to the session and starts a selection in the same
    # gesture; a plain click only moves the keys
    in_session = act is not None and act[0] == "session" and not m and shows_lines(s)
    if btn == 2 and pressed:
        if not in_session:
            return False
        if s.takes_mouse:
            return False  # the program's, as today
        if st and st["sid"] == s.sid:
            copy(app)
        return True  # without a selection: nothing
    if btn == 0 and pressed:
        if in_session and s.lines and not s.takes_mouse:
            rect = next(((h[0], h[1], h[2] - h[0], h[3] - h[1]) for h in hits if h[4] == ("session",)), None)
            if rect:
                app.focus = "session"
                t = app.now()
                lc = app.last_click
                n = lc[2] % 3 + 1 if lc and (x, y) == lc[1] and t - lc[0] <= MULTI else 1
                app.last_click = (t, (x, y), n)
                st = dict(sid=s.sid, rect=rect, mode="rect" if alt else "run",
                          unit={1: "char", 2: "word", 3: "line"}[n],
                          drag=True, edge=0, sig=None, px=x, py=y)
                p = _point(app, st, x, y)
                st["p"] = p
                if st["unit"] == "word":
                    st["as"], st["ae"] = word_span(s, p[0], p[1], rect[2])
                elif st["unit"] == "line":
                    st["as"], st["ae"] = line_span(s, p[0], rect[2])
                else:
                    st["as"] = st["ae"] = p
                app.sel_text = st
                return True
        if st:
            app.sel_text = None  # any left click ends it
        return False
    return False


# ---------------------------------------------------------------- snapshot mode
# owner, 2026-12-18 (#1298, T1-T5, S2, S4, S5): Toggle snapshot mode freezes
# the whole screen as it was (session, drawer, band, frames, any toast) and
# every press, drag and right-click anywhere selects on that picture, even
# over a program that takes the mouse. Screen only, no history: the wheel
# does nothing. Each screen row copies as one line, characters as shown, no
# colours. A right-click with no selection copies the whole screen.

def _grid_ch(pic, y, x):
    if 0 <= y < len(pic) and 0 <= x < len(pic[y]):
        ch = pic[y][x][0]
        if ch == "" and x > 0:
            ch = pic[y][x - 1][0]
        return ch or " "
    return " "


def _grid_word(pic, y, x):
    if not is_word(_grid_ch(pic, y, x)):
        return (y, x), (y, x)
    a = x
    while a > 0 and is_word(_grid_ch(pic, y, a - 1)):
        a -= 1
    b = x
    while b < len(pic[y]) - 1 and is_word(_grid_ch(pic, y, b + 1)):
        b += 1
    return (y, a), (y, b)


def snap_rows(app, st):
    pic = app.snapshot["pic"]
    W = len(pic[0])
    p, a0, a1 = st["p"], st["as"], st["ae"]
    if st["unit"] == "char":
        a, b = a0, p
    else:
        ps, pe = _grid_word(pic, *p) if st["unit"] == "word" else ((p[0], 0), (p[0], W - 1))
        if p < a0:
            a, b = ps, a1
        elif p > a1:
            a, b = a0, pe
        else:
            a, b = a0, a1
    a, b = (a, b) if a <= b else (b, a)
    if st["mode"] == "rect":
        c0, c1 = sorted([a[1], b[1]] if st["unit"] != "char" else [a0[1], p[1]])
        return [(y, c0, c1) for y in range(a[0], b[0] + 1)]
    return [(y, a[1] if y == a[0] else 0, b[1] if y == b[0] else W - 1) for y in range(a[0], b[0] + 1)]


def snap_text(app, rs):
    pic = app.snapshot["pic"]
    out = []
    for y, c0, c1 in rs:
        out.append("".join(ch for ch, _ in pic[y][c0:c1 + 1] if ch != "" and ch not in INVISIBLE).rstrip(" "))
    return "\n".join(out)  # T3: each screen row one line, nothing joined


def snap_copy(app):
    """The selection, or with none (S2) the whole screen as captured."""
    snap = app.snapshot
    if not snap or "pic" not in snap:
        return
    pic = snap["pic"]
    st = app.snap_sel
    rs = snap_rows(app, st) if st and not st["drag"] else [(y, 0, len(pic[0]) - 1) for y in range(len(pic))]
    data = snap_text(app, rs).encode("utf-8")
    app.snap_sel = None
    if len(data) > LARGEST:
        app.notify("Selection too large to copy (over 64 KiB)")
    else:
        app.clip_out = base64.b64encode(data).decode()
        app.notify("Sent to your terminal's clipboard")


def snap_mouse(app, b, x, y, pressed):
    snap = app.snapshot
    if not snap or "pic" not in snap:
        return
    pic = snap["pic"]
    H, W = len(pic), len(pic[0])
    btn, alt, motion, wheel = b & 3, bool(b & 8), bool(b & 32), bool(b & 64)
    if wheel:
        return  # T2: no history in the mode
    x, y = max(0, min(W - 1, x)), max(0, min(H - 1, y))
    st = app.snap_sel
    if st and st["drag"]:
        if motion and pressed:
            st["p"] = (y, x)
        elif not pressed:
            st["drag"] = False
            if st["unit"] == "char" and st["p"] == st["as"]:
                app.snap_sel = None
        return
    if motion:
        return
    if btn == 2 and pressed:
        snap_copy(app)
        return
    if btn == 0 and pressed:
        t = app.now()
        lc = app.last_click
        n = lc[2] % 3 + 1 if lc and (x, y) == lc[1] and t - lc[0] <= MULTI else 1
        app.last_click = (t, (x, y), n)
        unit = {1: "char", 2: "word", 3: "line"}[n]
        st = dict(mode="rect" if alt else "run", unit=unit, drag=True, p=(y, x))
        if unit == "word":
            st["as"], st["ae"] = _grid_word(pic, y, x)
        elif unit == "line":
            st["as"], st["ae"] = (y, 0), (y, W - 1)
        else:
            st["as"] = st["ae"] = (y, x)
        app.snap_sel = st


def snap_draw(ui):
    app, cv = ui.app, ui.cv
    st = app.snap_sel
    if not st:
        return
    fill = ui.hl_fill()
    for y, c0, c1 in snap_rows(app, st):
        for x in range(c0, c1 + 1):
            if 0 <= y < cv.h and 0 <= x < cv.w:
                cell = cv.cells[y][x]
                cell[1] = (cell[1] + ";" + fill) if cell[1] else fill
