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
    "drawer-pages": ["ctrl+s", "pgdn", "end", "home", "+", "+", "-"],
    "large": ["ctrl+g"],
    "large-search": ["ctrl+g", "r", "u", "n"],
    "large-machine": ["ctrl+g", "l", "a", "p"],
    "large-enter": ["ctrl+g", "d", "e", "p", "enter"],
    "large-from-slash": ["ctrl+s", "/", "w", "e", "b"],
    "palette": ["ctrl+p"],
    "palette-query": ["ctrl+p", "n", "o", "t", "e"],
    "palette-run-note": ["ctrl+p", "n", "o", "t", "e", "enter"],
    "palette-prefixed": [P, "2", "ctrl+p", P, "p"],
    "keys": [P, "?"],
    "keys-capture": [P, "?", "down", "down", "enter", "f5", "ctrl+]", "ctrl+b"],
    "keys-resetall": [P, "?", "R"],
    "links": [P, "l"],
    "links-pair": [P, "l", "p", "l", "a", "b", ".", "l", "a", "n", "tab", "1", "2", "3", "4", "5", "6", "7", "8", "enter"],
    "links-edit": [P, "l", "down", "e"],
    "links-forget": [P, "l", "delete"],
    "links-palette": [P, "l", "ctrl+p", "d", "i", "s"],
    "ann": [P, "d"],
    "ann-type": [P, "d", "end", "-", "v", "2", "tab", "right", "down", "tab", "x"],
    "ann-colour": [P, "c", "left", "left", "down"],
    "ann-note": [P, "n", "enter", "S", "e", "e", " ", "S", "a", "m"],
    "ann-revert": [P, "n", "x", "y", "ctrl+r"],
    "ann-ro": ["alt+down", "alt+down", "alt+down", "alt+down", "alt+down", P, "d"],
    "delete": [P, "k"],
    "delete-confirm": [P, "k", "tab", "enter"],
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
    "jump-none": [P, "j"],
    "hide-all": [P, "h"],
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
                keys(a, "ctrl+s", "down", "enter", P, "d", "tab", "esc", P, "j", wait=2.0)
                n += 1
    # the editor with every scene while open, and the save failure path
    a = make()
    keys(a, P, "d", "x")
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
    keys(a, P, "k", "tab", "enter", wait=3.0)
    assert a.by(first) is None and a.sel is not None
    # pairing a relay ends in the naming form
    a = make()
    keys(a, P, "l", "p", *list("lab.lan"), "tab", *list("1234-5678"), "enter", wait=2.0)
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
    print("ok: %d screens rendered and driven" % n)


if __name__ == "__main__":
    main()
