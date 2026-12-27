"""PROTOTYPE: drive the prototype headless with scripted keys and dump screens.

    python3 -m look1284.check            (from the prototypes directory)
    python3 -m look1284.check dump NAME  (print one scenario's screens)

Checks the layout as text only; colours are never seen here."""
import sys

from . import draw
from .app import App
from .keys import parse
from .main import handle
from .term import HOST

HOST.update(fg=(220, 220, 220), bg=(20, 22, 27), truecolor=True,
            palette={2: (152, 195, 121), 3: (229, 192, 123)})


class Clock:
    t = 1000.0

    def __call__(self):
        return self.t


def make(W=117, H=31):
    c = Clock()
    a = App(W, H, now=c)
    a._clock = c
    return a


def frame(a):
    cv, ui = draw.render(a)
    a._hits = ui.hits
    return cv


def keys(a, *names, wait=0.0):
    for n in names:
        if isinstance(n, bytes):
            for ev in parse(n):
                handle(a, ev, getattr(a, "_hits", ()))
        elif isinstance(n, tuple):
            handle(a, n, getattr(a, "_hits", ()))
        else:
            handle(a, ("key", n), getattr(a, "_hits", ()))
        a.tick()
        frame(a)
    if wait:
        step(a, wait)


def step(a, secs):
    n = int(secs / 0.1)
    for _ in range(n):
        a._clock.t += 0.1
        a.tick()
        frame(a)


P = "ctrl+]"

SCENARIOS = {
    "start": [],
    "drawer-focus": ["ctrl+s", "down", "down"],
    "drawer-enter": ["ctrl+s", "down", "down", "enter"],
    "drawer-close": ["ctrl+s", "ctrl+s"],
    "drawer-reopen": ["ctrl+s", "ctrl+s", "ctrl+s"],
    "prefix-tab": [P, "tab"],
    "rail": [("mouse", 0, 25, 0, True)],
    "rail-keys": [("mouse", 0, 25, 0, True), "ctrl+s", "down", "down"],
    "ann-left": ["ctrl+e", ("mouse", 0, 40, 8, True), ("mouse", 0, 40, 8, False), "l", "s"],
    "drawer-pages": ["ctrl+s", "pgdn", "end", "home", "+", "+", "-"],
    "large": ["ctrl+g"],
    "large-search": ["ctrl+g", "r", "u", "n"],
    "large-machine": ["ctrl+g", "l", "a", "p"],
    "large-enter": ["ctrl+g", "d", "e", "p", "enter"],
    "large-from-slash": ["ctrl+s", "/", "w", "e", "b"],
    "palette": ["ctrl+p"],
    "palette-query": ["ctrl+p", "n", "o", "t", "e"],
    "palette-pair": ["ctrl+p", "p", "a", "i", "r", "enter"],
    "palette-edit": ["ctrl+p", "e", "d", "i", "t", " ", "r", "enter"],
    "palette-run-note": ["ctrl+p", "n", "o", "t", "e", "enter"],
    "palette-prefixed": [P, "2", "ctrl+p", "ctrl+p"],
    "keys": ["ctrl+b"],
    "keys-capture": ["ctrl+b", "down", "down", "enter", "f5", "ctrl+]", "ctrl+b"],
    "keys-resetall": ["ctrl+b", "tab", "tab", "tab", "tab", " "],
    "keys-search": ["ctrl+b", "n", "o", "t", "e"],
    "keys-search-none": ["ctrl+b", "z", "z", "z"],
    "links": ["ctrl+l"],
    "links-pair": ["ctrl+l", "p", "l", "a", "b", ".", "l", "a", "n", "tab", "1", "2", "3", "4", "5", "6", "7", "8", "enter"],
    "links-edit": ["ctrl+l", "down", "e"],
    "links-forget": ["ctrl+l", "delete"],
    "links-palette": ["ctrl+l", "ctrl+p", "d", "i", "s"],
    "ann": ["ctrl+e"],
    "ann-type": ["ctrl+e", "end", "-", "v", "2", "tab", "right", "down", "tab", "x"],
    "ann-colour": ["ctrl+u", "left", "left", "down"],
    "ann-note": [P, "n", "enter", "S", "e", "e", " ", "S", "a", "m"],
    "ann-revert": [P, "n", "x", "y", "ctrl+r"],
    "ann-ro": ["alt+down", "alt+down", "alt+down", "alt+down", "alt+down", "ctrl+e"],
    "delete": ["ctrl+k"],
    "delete-confirm": ["ctrl+k", "tab", "enter"],
    "next": ["alt+down", "alt+down"],
    "dash": ["alt+down", "alt+down", "alt+down"],
    "logs": ["alt+down", "alt+down", "alt+down", "alt+down"],
    "deploy": ["alt+down"] * 5,
    "makeall": ["alt+down"] * 6,
    "psql": ["alt+down"] * 7,
    "tests": ["alt+down"] * 8,
    "shell": ["alt+down", "l", "s", "enter", "e", "c", "h", "o", " ", "h", "i"],
    "prefix-twice": ["alt+down", P, P],
    "prefix-ctrl": ["alt+down", P, "ctrl+s"],
    "jump-none": ["ctrl+f"],
    "hide-all": ["ctrl+o"],
    "copy": ["ctrl+y"],
    "exit": [P, "x"],
    "menu": ["f12"],
    "old": ["f12", "v", "right"],
    "chrome-off": ["f12", "c"],
    "chrome-off-notint": ["f12", "c", "f12", "t", "ctrl+s"],
    "notint-on": ["f12", "t", "ctrl+s"],
}

SCENES = ["attention", "link", "ends", "deleted", "annotated", "new", "elsewhere", "overflow", "savefail",
          "pairagain", "store"]


def run(name, seq, W=117, H=31, chrome=True):
    a = make(W, H)
    a.chrome = chrome
    frame(a)
    keys(a, *seq, wait=0.5)
    return a, frame(a)


def selection_checks():
    """#1298 round 1: rectangles, words, lines, soft wraps, history, what ends it."""
    import base64

    def at(a):
        frame(a)
        return next((h[0], h[1], h[2] - h[0], h[3] - h[1]) for h in a._hits if h[4] == ("session",))

    def drag(a, b0, x0, y0, x1, y1):
        keys(a, ("mouse", b0, x0, y0, True), ("mouse", b0 | 32, x1, y1, True), ("mouse", b0, x1, y1, False))

    def copied(a):
        out = base64.b64decode(a.clip_out).decode()
        a.clip_out = None
        return out

    # Alt-drag: a rectangle
    a = make()
    sx, sy, sw, sh = at(a)
    drag(a, 8, sx + 2, sy + 1, sx + 5, sy + 3)
    assert a.sel_text["mode"] == "rect"
    keys(a, ("mouse", 2, sx + 1, sy + 1, True))
    assert copied(a) == "c  d\ncarg\n Com", "rectangle"
    # double-click a word, triple-click the logical line
    a = make()
    sx, sy, sw, sh = at(a)
    keys(a, ("mouse", 0, sx + 13, sy + 1, True), ("mouse", 0, sx + 13, sy + 1, False),
         ("mouse", 0, sx + 13, sy + 1, True), ("mouse", 0, sx + 13, sy + 1, False))
    assert a.sel_text and a.sel_text["unit"] == "word"
    keys(a, ("mouse", 2, sx, sy, True))
    assert copied(a) == "Cargo.toml", "word"
    # the web session: a URL soft-wrapped at 40 columns
    a = make()
    web = next(s for s in a.sessions if s.name == "web")
    a.switch(web.sid)
    sx, sy, sw, sh = at(a)
    net = "".join(t for ln in web.lines[3:-1] for t, _ in ln)
    url = net.split("Network: ")[1]
    keys(a, ("mouse", 0, sx + 20, sy + 4, True), ("mouse", 0, sx + 20, sy + 4, False),
         ("mouse", 0, sx + 20, sy + 4, True), ("mouse", 0, sx + 20, sy + 4, False))
    keys(a, ("mouse", 2, sx, sy, True))
    assert copied(a) == url, "a word across a soft wrap"
    t0 = a.now()
    a._clock.t += 1
    for _ in range(3):
        keys(a, ("mouse", 0, sx + 1, sy + 4, True), ("mouse", 0, sx + 1, sy + 4, False))
    assert a.sel_text["unit"] == "line"
    keys(a, ("mouse", 2, sx, sy, True))
    assert copied(a) == net.rstrip(" "), "the logical line, joined"
    # a run across the wrap joins it; a real line end keeps its break
    a._clock.t += 1
    drag(a, 0, sx, sy + 2, sx + sw - 1, sy + 3)
    keys(a, ("mouse", 2, sx, sy, True))
    assert copied(a) == "  ➜  Local:   http://localhost:5173/\n" + web.lines[3][0][0], "run"
    # a right-click without a selection does nothing
    keys(a, ("mouse", 2, sx + 3, sy + 1, True))
    assert a.clip_out is None and a.sel_text is None
    # the logs: a drag held above the top edge scrolls into history, and the
    # selection keeps its lines; the wheel keeps it too
    a = make()
    logs = next(s for s in a.sessions if s.name == "logs")
    a.switch(logs.sid)
    sx, sy, sw, sh = at(a)
    keys(a, ("mouse", 0, sx + 3, sy + 5, True), ("mouse", 32, sx + 3, sy - 1, True))
    first = a.sel_text["as"]
    step(a, 1.0)
    assert logs.scroll > 0 and a.sel_text["p"][0] < first[0] - 4, (logs.scroll, a.sel_text)
    keys(a, ("mouse", 0, sx + 3, sy - 1, False))
    keys(a, ("mouse", 65, sx + 3, sy + 3, True))
    assert a.sel_text and a.sel_text["as"] == first
    # Copy selection from the palette; unavailable without one
    keys(a, "ctrl+p")
    assert a.unavailable("selection.copy") == ""
    a.run("selection.copy", from_palette=True)
    assert a.clip_out and a.sel_text is None
    assert a.unavailable("selection.copy") == "No text selected"
    # on the alternate screen the drag stays at the edge
    a = make()
    a.switch(logs.sid)
    s = a.cur()
    s.alt = True
    sx, sy, sw, sh = at(a)
    keys(a, ("mouse", 0, sx + 3, sy + 5, True), ("mouse", 32, sx + 3, sy - 1, True))
    step(a, 1.0)
    assert s.scroll == 0 and a.sel_text["p"][0] == seltext_start(s, sh), a.sel_text
    # output rewriting a selected cell ends it; output that only scrolls keeps it
    a = make()
    sx, sy, sw, sh = at(a)
    drag(a, 0, sx, sy + 1, sx + 6, sy + 1)
    a.cur().lines.append([("more output", "")])
    frame(a)
    assert a.sel_text, "appended output keeps it"
    a.cur().lines[1] = [("rewritten", "")]
    frame(a)
    assert a.sel_text is None, "a rewritten cell ends it"
    # a command key keeps it; switching session ends it
    a = make()
    sx, sy, sw, sh = at(a)
    drag(a, 0, sx, sy + 1, sx + 6, sy + 1)
    keys(a, "ctrl+p", "esc")
    assert a.sel_text
    keys(a, "alt+down")
    assert a.sel_text is None


def round2_checks():
    """#1298 round 2: the notice, the drawer's keys; snapshot mode."""
    import base64

    def at(a):
        frame(a)
        return next((h[0], h[1], h[2] - h[0], h[3] - h[1]) for h in a._hits if h[4] == ("session",))

    def copied(a):
        out = base64.b64decode(a.clip_out).decode()
        a.clip_out = None
        return out

    # Q9: the copy command's notice, not a toast
    a = make()
    sx, sy, sw, sh = at(a)
    n = len(a.toasts)
    keys(a, ("mouse", 0, sx, sy + 1, True), ("mouse", 32, sx + 6, sy + 1, True), ("mouse", 0, sx + 6, sy + 1, False))
    keys(a, ("mouse", 2, sx, sy, True))
    assert a.notice[0] == "Sent to your terminal's clipboard" and len(a.toasts) == n, (a.notice, a.toasts)
    # Q11: with the drawer's keys, a drag on the session moves them and selects
    a = make()
    sx, sy, sw, sh = at(a)
    keys(a, "ctrl+s")
    assert a.focus == "drawer"
    keys(a, ("mouse", 0, sx, sy + 1, True), ("mouse", 32, sx + 6, sy + 1, True), ("mouse", 0, sx + 6, sy + 1, False))
    assert a.focus == "session" and a.sel_text, "moves the keys and selects"
    keys(a, "ctrl+s", ("mouse", 0, sx + 3, sy + 1, True), ("mouse", 0, sx + 3, sy + 1, False))
    assert a.focus == "session" and a.sel_text is None, "a plain click only moves the keys"

    # snapshot mode
    def snap_on(a):
        a.run("session.snapshot")
        frame(a)
        assert a.snapshot and "pic" in a.snapshot

    def pic_text(a):
        return ["".join(c[0] for c in row).rstrip(" ") for row in a.snapshot["pic"]]

    a = make()
    a.toasts = []
    sx, sy, sw, sh = at(a)
    snap_on(a)
    shown = frame(a).text()
    assert "Snapshot" in shown[0] and "Snapshot" not in pic_text(a)[0], "T4: the cue is never copied"
    assert not a.viewed(a.cur()), "T4: frozen is not viewed"
    # S2: a right-click with no selection copies the whole screen; the mode stays
    keys(a, ("mouse", 2, 5, 5, True))
    assert copied(a) == "\n".join(pic_text(a)) and a.snapshot
    assert a.notice[0] == "Sent to your terminal's clipboard"
    # T1: a drag on a drawer row selects; it does not switch
    first = a.sel
    keys(a, ("mouse", 0, 1, 2, True), ("mouse", 32, 8, 3, True), ("mouse", 0, 8, 3, False))
    assert a.sel == first and a.snap_sel
    keys(a, ("mouse", 2, 0, 0, True))
    rows = pic_text(a)
    assert copied(a) == rows[2][1:] + "\n" + rows[3][:9].rstrip(" "), "a run over the drawer"
    # Alt-drag: a rectangle, each row one line
    keys(a, ("mouse", 8, sx, sy, True), ("mouse", 40, sx + 4, sy + 2, True), ("mouse", 8, sx + 4, sy + 2, False))
    keys(a, ("mouse", 2, 0, 0, True))
    pic = a.snapshot["pic"]
    want = "\n".join("".join(c[0] for c in pic[y][sx:sx + 5]).rstrip(" ") for y in range(sy, sy + 3))
    assert copied(a) == want
    # T1: the session keeps running under it; the picture does not change
    before = [r[:] for r in frame(a).text()]
    a.cur().lines.append([("new output", "")])
    a.scene("attention")
    assert frame(a).text() == before, "frozen"
    # T2: the wheel does nothing
    keys(a, ("mouse", 64, sx + 3, sy + 3, True))
    assert a.cur().scroll == 0 and frame(a).text() == before
    # T1: a program that takes the mouse: still selects
    a.cur().takes_mouse = True
    keys(a, ("mouse", 0, sx, sy, True), ("mouse", 32, sx + 3, sy, True), ("mouse", 0, sx + 3, sy, False))
    assert a.snap_sel
    # T5: the palette opens over it; Escape keeps the mode; Copy selection
    # with no selection copies the whole screen
    keys(a, "ctrl+p")
    assert a.palette and a.snapshot
    keys(a, "esc")
    assert a.snapshot
    a.snap_sel = None
    a.run_from_palette("selection.copy", None)
    assert copied(a) == "\n".join(pic_text(a)) and a.snapshot
    # any other command turns it off first
    a.run_from_palette("bell.toggle", None)
    assert a.snapshot is None
    # S4: a key that would reach the session turns it off and reaches it
    a = make()
    at(a)
    snap_on(a)
    keys(a, "x")
    assert a.snapshot is None and a.cur().input == "x"
    # S5: a resize, switching session, the session ending
    a = make()
    at(a)
    snap_on(a)
    a.W += 3
    frame(a)
    assert a.snapshot is None, "resize"
    snap_on(a)
    a.switch(a.sessions[1].sid)
    assert a.snapshot is None, "switch"
    snap_on(a)
    a.cur().kind = "final"
    keys(a)
    a.tick()
    assert a.snapshot is None, "ended"
    # T4: with every drawer hidden there is no band: a notice says so, and
    # the picture is captured without it
    a = make()
    at(a)
    keys(a, "ctrl+o")
    snap_on(a)
    shown = "\n".join(frame(a).text())
    assert "Snapshot: select and right-click to copy, type to return" in shown
    assert "Snapshot:" not in "\n".join(pic_text(a))
    # T1: a toast that arrives waits, and shows once the mode is off
    a = make()
    a.toasts = []
    at(a)
    snap_on(a)
    a.scene("attention")
    step(a, 6)
    assert a.toasts and not a.toasts[0].get("shown_at"), "waits"
    keys(a, "x")
    step(a, 0.2)
    assert a.toasts[0].get("shown_at"), "shows after"


def seltext_start(s, sh):
    from .seltext import view_start
    return view_start(s, sh)


def main():
    if len(sys.argv) > 2 and sys.argv[1] == "dump":
        name = sys.argv[2]
        W = int(sys.argv[3]) if len(sys.argv) > 3 else 117
        H = int(sys.argv[4]) if len(sys.argv) > 4 else 31
        chrome = not (len(sys.argv) > 5 and sys.argv[5] == "off")
        seq = SCENARIOS.get(name)
        if seq is None:
            seq = ["f12", [k for k in draw.MENU if len(k) > 2 and k[2] == name][0][0]]
        a, cv = run(name, seq, W, H, chrome)
        for line in cv.text():
            print(line.rstrip())
        return
    n = 0
    sizes = [(117, 31), (80, 24), (60, 14), (40, 10), (30, 6), (20, 4), (12, 3)]
    for (W, H) in sizes:
        for chrome in (True, False):
            for name, seq in SCENARIOS.items():
                run(name, seq, W, H, chrome)
                n += 1
            for sc in SCENES:
                a = make(W, H)
                a.chrome = chrome
                frame(a)
                a.scene(sc)
                frame(a)
                keys(a, "ctrl+s", "down", "enter", "ctrl+e", "tab", "esc", "ctrl+f", wait=2.0)
                n += 1
    # the editor with every scene while open, and the save failure path
    a = make()
    keys(a, "ctrl+e", "x")
    a.scene("savefail")
    keys(a, "tab", "esc", "esc")
    assert a.ann is None, "second Escape discards"
    a = make()
    keys(a, P, "n")
    a.scene("annotated")
    frame(a)
    assert a.ann["msg"] == "Changed on another monitor"
    # delete runs to removal and the selection falls back
    a = make()
    first = a.sel
    keys(a, "ctrl+k", "tab", "enter", wait=3.0)
    assert a.by(first) is None and a.sel is not None
    # pairing a relay ends in the naming form
    a = make()
    keys(a, "ctrl+l", "p", *list("lab.lan"), "tab", *list("1234-5678"), "enter", wait=2.0)
    assert a.links["form"] and a.links["form"]["kind"] == "name", a.links["form"]
    # the prefix twice sends one prefix
    a = make()
    keys(a, "alt+down", P, P)
    assert a.cur().input == "^]", a.cur().input
    # Prefixed mode: Ctrl+P goes to the session
    a = make()
    keys(a, "alt+down", P, "2", "ctrl+p")
    assert a.palette is None and a.cur().input.endswith("^P")
    # mouse: a click on a row switches; on the toast dismisses
    a = make()
    frame(a)
    keys(a, ("mouse", 0, 3, 7, True))
    assert a.sel == a.sessions[1].sid, "click on the second row"
    # the palette over the links dialog runs a relay command on its relay
    a = make()
    keys(a, "ctrl+l", "down", "ctrl+p", *list("disconnect"), "enter")
    assert a.relays["laptop"].state == "Disconnected", a.relays["laptop"].state
    # the attention jump selects the session and dismisses its toast
    a = make()
    keys(a, "alt+down")
    a.scene("attention")
    frame(a)
    target = [s for s in a.sessions if a.status(s) == "Needs attention" and s.sid != a.sel]
    keys(a, "ctrl+f")
    assert a.sel in [t.sid for t in target] or a.status(a.cur()) == "Needs attention"
    assert not any(t.get("sid") == a.sel for t in a.toasts)
    # dragging the drawer's border changes its width
    a = make()
    frame(a)
    assert a.dwidth == 30, a.dwidth  # 15% of 117, at least 30 (#1306)
    keys(a, ("mouse", 0, 29, 10, True), ("mouse", 32, 21, 10, True), ("mouse", 0, 21, 10, False))
    assert a.dwidth == 22, a.dwidth  # the user may go under 30
    # the wheel over the drawer scrolls without moving the highlight
    a = make()
    keys(a, "ctrl+s")
    hi = a.hi
    keys(a, ("mouse", 65, 3, 10, True))
    assert a.hi == hi and a.dscroll == 4, (a.hi, hi, a.dscroll)
    # five events: three toasts and the overflow toast
    a = make()
    a.toasts = []
    a.scene("overflow")
    assert [t["kind"] for t in a.toasts][-1] == "overflow", a.toasts
    # an attention toast rings the bell once, when drawn
    a = make()
    a.toasts = []
    keys(a, "alt+down")
    a.scene("attention")
    frame(a)
    frame(a)
    assert a.bell_out == 1, a.bell_out
    # the colour picker: Left/Right wrap within a row, Up/Down to the bright form
    a = make()
    keys(a, "ctrl+u")
    assert a.ann["colour"] == "cyan"
    keys(a, "right", "right", "right")
    assert a.ann["colour"] == "black", a.ann["colour"]
    keys(a, "down")
    assert a.ann["colour"] == "bright-black"
    keys(a, "left")
    assert a.ann["colour"] == "bright-white"
    keys(a, "right", "up")
    assert a.ann["colour"] == "black"
    # selecting text in the session and copying it with a right-click
    import base64
    a = make()
    frame(a)
    sx, sy, sw, sh = next((h[0], h[1], h[2] - h[0], h[3] - h[1]) for h in a._hits if h[4] == ("session",))
    keys(a, ("mouse", 0, sx, sy + 1, True), ("mouse", 32, sx + 40, sy + 2, True), ("mouse", 0, sx + 40, sy + 2, False))
    keys(a, ("mouse", 2, sx + 3, sy + 1, True))
    assert base64.b64decode(a.clip_out).decode() == "src  docs  Cargo.toml  README.md\n$ cargo build", a.clip_out
    assert a.cur().input == "" and a.sel_text is None
    # typing ends a selection and reaches the session as usual
    a = make()
    frame(a)
    keys(a, ("mouse", 0, sx, sy, True), ("mouse", 32, sx + 5, sy, True), ("mouse", 0, sx + 5, sy, False), "x")
    assert a.sel_text is None and a.cur().input == "x"
    # a program that takes the mouse keeps it: no selection
    a = make()
    frame(a)
    a.cur().takes_mouse = True
    keys(a, ("mouse", 0, sx, sy, True), ("mouse", 32, sx + 5, sy, True), ("mouse", 0, sx + 5, sy, False))
    assert a.sel_text is None
    # a drag from the session into the drawer stays in the session
    a = make()
    frame(a)
    keys(a, ("mouse", 0, sx + 2, sy + 1, True), ("mouse", 32, 0, sy + 40, True), ("mouse", 0, 0, sy + 40, False))
    assert a.sel_text["p"] == (len(a.cur().lines) - 1, 0), a.sel_text  # held at the session's edge
    # a press in the drawer or the band never starts one
    a = make()
    frame(a)
    keys(a, ("mouse", 0, 3, sy + 1, True), ("mouse", 32, sx + 5, sy + 1, True), ("mouse", 0, sx + 5, sy + 1, False))
    assert a.sel_text is None
    selection_checks()
    round2_checks()
    # owner, 2026-12-18: the picked colour previews on the drawer's row too
    a = make()
    keys(a, "ctrl+u", "right")
    picked = a.ann["colour"]
    cv = frame(a)
    from .term import FG
    assert cv.cells[3][0][0] == "█" and FG[picked] in cv.cells[3][0][1].split(";"), (picked, cv.cells[3][0])
    # dialogs: a gray rounded line; the palette's field is its first row
    a = make()
    keys(a, "ctrl+p")
    t = frame(a).text()
    top = [i for i, ln in enumerate(t) if "╭" in ln][0]
    x0 = t[top].index("╭")
    assert t[top + 1][x0 + 2:x0 + 4] == "[ " and "Commands" not in t[top], t[top:top + 2]
    # centred on the screen (owner, 2026-12-18)
    bottom = [i for i, ln in enumerate(t) if "╰" in ln[x0:x0 + 1]][0]
    assert abs(top - (len(t) - 1 - bottom)) <= 1, (top, bottom)
    # the confirmation's buttons: Tab focuses, Space presses
    a = make()
    keys(a, "ctrl+k", "tab", " ")
    assert a.confirm is None and a.sessions[0].pending == "Terminating", a.sessions[0].pending
    a = make()
    keys(a, "ctrl+k", " ")
    assert a.confirm is None and not a.sessions[0].pending
    # the links dialog's buttons: Tab reaches them, Enter presses Pair
    a = make()
    keys(a, "ctrl+l", "tab", "enter")
    assert a.links["form"] and a.links["form"]["kind"] == "pair"
    # in the form, Tab walks past the fields to Cancel, Space presses it
    keys(a, "tab", "tab", " ")
    assert a.links["form"] is None
    # focus is back on Pair; Shift+Tab to the list, again to Close
    assert a.links["btn"] == 0
    keys(a, "btab", "btab", " ")
    assert a.links is None
    # the large drawer: the list above, the annotations below
    a = make()
    keys(a, "ctrl+g")
    t = frame(a).text()
    note = [i for i, ln in enumerate(t) if "│ Name    api" in ln]
    rows = [i for i, ln in enumerate(t) if "▶ api" in ln]
    assert note and rows and note[0] > rows[0] and t[note[0] - 1].startswith("├"), (note, rows)
    # owner, 2026-12-18: the prefix then Tab moves the keys to the sessions drawer
    a = make()
    keys(a, "alt+down", P, "tab")
    assert a.focus == "drawer" and a.hi == a.sel and a.cur().input == "", (a.focus, a.cur().input)
    keys(a, P, "tab")
    assert a.focus == "session"
    a = make()
    keys(a, "ctrl+o", P, "tab")
    assert not a.hidden_all and a.drawer == "small" and a.focus == "drawer"
    a = make()
    keys(a, "ctrl+s", "ctrl+s")
    assert a.drawer == "hidden"
    keys(a, P, "btab")
    assert a.drawer == "small" and a.focus == "drawer"
    a = make()
    keys(a, P, "2", P, "tab")
    assert a.focus == "drawer", "Prefixed mode too"
    # owner, 2026-12-18: a click in the session leaves the editor open and
    # gives the keys back; typing then reaches the session
    a = make()
    keys(a, "ctrl+e", "end", "!")
    sx, sy, sw, sh = next((h[0], h[1], h[2] - h[0], h[3] - h[1]) for h in a._hits if h[4] == ("session",))
    keys(a, ("mouse", 0, sx + 5, sy + 1, True), ("mouse", 0, sx + 5, sy + 1, False), "l", "s")
    assert a.ann and not a.ann["active"] and a.modal() is None, a.ann
    assert a.cur().input == "ls" and a.cur().name == "api!", (a.cur().input, a.cur().name)
    t = frame(a).text()
    assert any("Annotations" in ln for ln in t), "the editor stays open"
    # a click on the note gives the editor the keys again, on the note
    note = next(h for h in a._hits if h[4] == ("afield", 2))
    keys(a, ("mouse", 0, note[0] + 3, note[1], True))
    assert a.ann["active"] and a.ann["field"] == 2 and a.modal() == "ann"
    # an inactive editor follows the selected session
    keys(a, ("mouse", 0, sx + 5, sy + 1, True), ("mouse", 0, sx + 5, sy + 1, False), "alt+down")
    assert a.ann["sid"] == a.sel and not a.ann["active"], (a.ann["sid"], a.sel)
    # the areas: the session, the drawer, the editor
    keys(a, P, "tab")
    assert a.area() == "drawer"
    keys(a, P, "tab")
    assert a.area() == "ann"
    keys(a, P, "tab")
    assert a.area() == "session" and a.ann
    keys(a, P, "btab")
    assert a.area() == "ann"
    # a field that cannot be saved keeps the keys
    a = make()
    keys(a, "ctrl+e", "x")
    a.save_fails = True
    keys(a, ("mouse", 0, sx + 5, sy + 1, True))
    assert a.ann["active"] and "Could not save" in a.ann["msg"], a.ann["msg"]
    # the wheel over a dialog's list moves its highlight one row a notch
    a = make()
    keys(a, "ctrl+p")
    box = next(h for h in a._hits if h[4][0] == "pentry")
    keys(a, ("mouse", 65, box[0] + 2, box[1], True), ("mouse", 65, box[0] + 2, box[1], True),
         ("mouse", 64, box[0] + 2, box[1], True))
    assert a.palette["hi"] == 1, a.palette["hi"]
    a = make()
    keys(a, "ctrl+g")
    first = a.large["hi"]
    box = next(h for h in a._hits if h[4][0] == "lrow")
    keys(a, ("mouse", 65, box[0] + 2, box[1], True))
    assert a.large["hi"] == a.large_rows()[1].sid and first == a.large_rows()[0].sid
    a = make()
    keys(a, "ctrl+b")
    was = a.key_sel()
    keys(a, ("mouse", 65, a.W // 2, 8, True))
    assert a.key_sel() != was
    a = make()
    keys(a, "ctrl+l")
    keys(a, ("mouse", 65, a.W // 2, 12, True))
    assert a.links["hi"] == 1, a.links["hi"]
    # owner, 2026-12-18: a click outside a dialog closes it; inside it does not
    a = make()
    keys(a, "ctrl+p")
    box = next(h for h in a._hits if h[4] == ("inside",) and h[5] == 3)
    keys(a, ("mouse", 0, box[0] + 3, box[1] + 1, True))
    assert a.palette, "a click inside keeps it"
    keys(a, ("mouse", 0, 2, a.H - 3, True))
    assert a.palette is None and a.sel == a.sessions[0].sid, "the click only closes"
    a = make()
    keys(a, "ctrl+k", ("mouse", 0, 1, 1, True))
    assert a.confirm is None and not a.sessions[0].pending, "outside a confirmation: Cancel"
    a = make()
    keys(a, "ctrl+g", ("mouse", 0, a.W - 3, 10, True))
    assert a.large is None
    a = make()
    keys(a, "ctrl+l", "p", ("mouse", 0, 1, a.H - 2, True))
    assert a.links and a.links["form"], "a form does not close"
    a = make()
    keys(a, "ctrl+b", ("mouse", 0, 1, a.H - 2, True))
    assert a.keys is None
    # behind a dialog every cell is darkened, as the web view's backdrop
    a = make()
    plain = frame(a).cells[12][a.W - 3][:]
    keys(a, "ctrl+p")
    cv = frame(a)
    from .term import resolve
    fg, bg, _ = resolve(cv.cells[12][a.W - 3][1])
    assert bg == tuple(round(c * 0.5) for c in HOST["bg"]), (plain, cv.cells[12][a.W - 3])
    box = next(h for h in a._hits if h[4] == ("inside",) and h[5] == 3)
    fg, bg, _ = resolve(cv.cells[box[1] + 1][box[0] + 1][1])
    assert bg[0] > HOST["bg"][0], "the dialog itself is not darkened: it sits on the tint"
    # no colour reply: no backdrop
    a = make()
    a.notint = True
    keys(a, "ctrl+p")
    fg, bg, _ = resolve(frame(a).cells[12][a.W - 3][1])
    assert bg == HOST["bg"]
    # owner, 2026-12-18: Key bindings searches as the palette does; a heading
    # shows only over a group with a command left; Reset all is a button
    a = make()
    keys(a, "ctrl+b", "r", "e", "l", "a", "y")
    heads = [h for h, c in a.key_rows() if h]
    assert heads == ["Links dialog"], heads
    assert a.key_sel() == "links.reconnect" and a.bindings["links.reconnect"] == ["local r"], "typing searches, never resets"
    keys(a, "backspace", "backspace", "backspace", "backspace", "backspace")
    assert len([h for h, c in a.key_rows() if h]) == 6
    keys(a, "z", "z", "z", "enter", "delete")
    assert a.key_sel() is None and not a.keys["capture"]
    a = make()
    keys(a, "ctrl+b", "delete")
    assert a.bindings["palette"] == [], a.bindings["palette"]
    keys(a, "tab", "tab", "tab", " ")
    assert a.bindings["palette"] == ["ctrl+p"], "Reset"
    keys(a, "tab", " ")
    assert a.confirm and a.confirm["kind"] == "resetall"
    a = make()
    keys(a, "ctrl+b", "tab", "tab", "tab", "tab", "tab", " ")
    assert a.keys is None, "Close"
    # owner, 2026-12-18: a relay command chosen in the palette while the links
    # dialog is closed opens it; Pair goes on to its form
    a = make()
    keys(a, "ctrl+p", *list("pair relay"), "enter")
    assert a.palette is None and a.links and a.links["form"] and a.links["form"]["kind"] == "pair", a.links
    a = make()
    keys(a, "ctrl+p", *list("forget relay"), "enter")
    bs = a.links_buttons()
    assert a.links and not a.links["form"] and bs[a.links["btn"]][0] == "links.forget"
    keys(a, "down")
    bs = a.links_buttons()
    assert a.links["hi"] == 1 and bs[a.links["btn"]][0] == "links.forget", "Down chooses the relay"
    keys(a, " ")
    assert a.confirm and a.confirm["kind"] == "forget" and a.confirm["relay"] == a.relay_list()[1].name
    a = make()
    keys(a, "ctrl+p", *list("pair relay"))
    t = "\n".join(frame(a).text())
    assert "Open the links dialog first" not in t and "P in the dialog" in t, "its key, not a reason"
    # owner, 2026-12-18: Direct mode's own Ctrl keys for the commands that
    # had only the prefix; Ctrl+H is Backspace and cannot be one
    for k, want in (("ctrl+e", "ann"), ("ctrl+b", "keys"), ("ctrl+l", "links"), ("ctrl+k", "confirm")):
        a = make()
        keys(a, k)
        assert a.modal() == want, (k, a.modal())
    a = make()
    keys(a, "ctrl+o")
    assert a.hidden_all
    a = make()
    keys(a, "ctrl+r")
    assert a.ann and a.ann["field"] == 0
    keys(a, "end", "x", "ctrl+r")
    assert a.ann and a.ann["name"] == "api", "in the editor Ctrl+R reverts the field"
    a = make()
    keys(a, "ctrl+u")
    assert a.ann and a.ann["field"] == 1
    a = make()
    keys(a, "alt+down", P, "ctrl+e")
    assert a.ann is None and a.cur().input.endswith("^E"), "the prefix sends the key through"
    a = make()
    keys(a, "alt+down", P, "2", "ctrl+e")
    assert a.ann is None and a.cur().input.endswith("^E"), "Prefixed mode: the session's"
    keys(a, P, "ctrl+e")
    assert a.ann, "Prefixed mode: prefix then Ctrl+E"
    # owner, 2026-12-18: one default key a command; Prefixed mode presses the
    # prefix then the same key
    from .app import COMMANDS
    assert all(len(c[2]) <= 1 for c in COMMANDS if c[0] not in ("sessions.next", "sessions.previous")), \
        [c[0] for c in COMMANDS if len(c[2]) > 1]
    a = make()
    keys(a, P, "down")
    assert a.sel == a.sessions[1].sid, "Direct: prefix then Down, the macOS fallback"
    keys(a, P, "up")
    assert a.sel == a.sessions[0].sid
    a = make()
    assert a.keys_of("session.annotations") == "Ctrl+E"
    keys(a, P, "2")
    assert a.keys_of("session.annotations") == "Ctrl+5 then Ctrl+E"
    keys(a, P, "alt+down")
    assert a.sel == a.sessions[1].sid, "Prefixed: prefix then Alt+Down"
    # owner, 2026-12-18: ≪ shrinks the drawer to a block a session, its
    # colour, a letter for its status; ≫ restores it
    a = make()
    frame(a)
    col = next(h for h in a._hits if h[4] == ("collapse",))
    keys(a, ("mouse", 0, col[0], 0, True))
    assert a.drawer == "rail" and a.sessions, a.drawer
    t = frame(a).text()
    assert t[0][2] == "≫" and t[2][:5] == "▶ N ◀", t[2][:6]
    letters = [t[2 + 2 * i][2] for i in range(len(a.sessions)) if 2 + 2 * i < a.H]
    assert letters[:7] == [draw.status_letter(a.status(x)) for x in a.sessions][:7], letters
    assert "R" in letters and "S" in letters and "I" in letters, letters
    keys(a, "ctrl+s", "down", "enter")
    assert a.sel == a.sessions[1].sid and a.drawer == "rail", "keys work in the rail"
    keys(a, ("mouse", 0, 2, 2 + 2 * 3, True))
    assert a.sel == a.sessions[3].sid, "a click on a block switches"
    keys(a, "esc", "ctrl+s", "ctrl+s")
    assert a.drawer == "hidden"
    keys(a, "ctrl+s")
    assert a.drawer == "rail", "a hidden collapsed drawer comes back collapsed"
    frame(a)
    keys(a, ("mouse", 0, 2, 0, True))
    assert a.drawer == "small" and "≪" in frame(a).text()[0]
    print("ok: %d screens rendered and driven" % n)


if __name__ == "__main__":
    main()
