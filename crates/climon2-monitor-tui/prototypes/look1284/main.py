"""PROTOTYPE: the terminal loop, the prototype menu and the mouse."""
import os
import select
import signal
import sys
import termios
import tty

from . import draw
from .app import App
from .keys import parse
from .term import query_colours

OLD = ["A", "B", "C", "D"]
SIZES = [None, (80, 24), (60, 14), (40, 10), (30, 6), (20, 4), (12, 3)]
MODAL_LAYER = {"confirm": 4, "palette": 3, "keys": 2, "links": 2, "large": 2, "ann": 2}


def menu_key(app, k):
    if k in ("f12", "esc", "ctrl+\\"):
        app.menu = None
        return
    for item in draw.MENU:
        if item[1] is None or item[0] != k:
            continue
        what = item[2]
        app.menu = None
        if what == "chrome":
            app.chrome = not app.chrome
        elif what == "notint":
            app.notint = not app.notint
        elif what == "hl":
            app.hl_bright = not app.hl_bright
        elif what == "namecol":
            app.name_colour = not app.name_colour
        elif what == "hints":
            app.key_hints = not app.key_hints
        elif what.startswith("lv:"):
            key = what[3:]
            app.lv[key] = not app.lv[key]
        elif what == "takesmouse":
            s = app.cur()
            if s:
                s.takes_mouse = not s.takes_mouse
        elif what == "size":
            i = SIZES.index(app.fake_size) if app.fake_size in SIZES else 0
            app.fake_size = SIZES[(i + 1) % len(SIZES)]
        elif what == "old":
            app.old = "A"
        elif what == "bar":
            app.bar = not app.bar
        elif what == "quit":
            app.quit = True
        else:
            app.scene(what)
        return


def handle(app, ev, hits=()):
    """One event from the host, as the loop and the checks both feed it."""
    if ev[0] == "key":
        k = ev[1]
        if k in ("f12", "ctrl+\\"):
            app.menu = None if app.menu else True
            return
        if app.menu is not None:
            return menu_key(app, k)
        if app.old:
            if k in ("left", "right"):
                i = OLD.index(app.old)
                app.old = OLD[(i + (1 if k == "right" else -1)) % 4]
            elif k == "esc":
                app.old = None
            return
        app.key(k)
    elif ev[0] == "paste":
        if app.menu is None and not app.old:
            app.paste(ev[1])
    elif ev[0] == "mouse":
        mouse(app, ev[1], ev[2], ev[3], ev[4], hits)


def find(hits, x, y, min_layer):
    best = None
    for hx0, hy0, hx1, hy1, action, layer in hits:
        if hx0 <= x < hx1 and hy0 <= y < hy1 and (layer >= min_layer or action[0] == "toast"):
            if best is None or layer >= best[1]:
                best = (action, layer)
    return best[0] if best else None


def mouse(app, b, x, y, pressed, hits):
    if app.menu is not None or app.old or app.exiting:
        return
    m = app.modal()
    min_layer = MODAL_LAYER.get(m, 0)
    if app.drag is not None:
        if b in (32, 0) and pressed:
            app.dwidth = max(12, min(app.size()[0] - 10, x + 1))
        if not pressed:
            app.drag = None
        return
    act = find(hits, x, y, min_layer)
    if m in ("confirm", "palette", "keys", "links", "large") and act is None and b in (0, 2) and pressed:
        # owner, 2026-12-18: a click outside a dialog closes it, as a tap
        # on the web view's backdrop does; the click does nothing else. A
        # form does not close (a links form, a key being captured), as there
        app.dismiss(m)
        return
    if m == "ann" and act is None and b == 0 and pressed:
        # owner, 2026-12-18: a click outside the editor (the session, a
        # row) gives the keys back and the editor stays open, as the web
        # view's drawer does; the click then does what it does there
        if not app.ann_leave():
            return
        m, min_layer = app.modal(), MODAL_LAYER.get(app.modal(), 0)
        act = find(hits, x, y, min_layer)
    if selection(app, b, x, y, pressed, act, m, hits):
        return
    if b in (64, 65):
        step = -1 if b == 64 else 1
        if act and act[0] in ("row", "border") and not m:
            p = app.pitch()
            app.dscroll = max(0, min(app.dscroll + p * step, max(0, len(app.sessions) * p - p)))
        elif m in ("palette", "large", "keys", "links") and act:
            app.wheel(step)  # the highlight, one row a notch
        elif act and act[0] == "session" and not m:
            s = app.cur()
            if s and s.lines and (s.ctl == "here" or s.kind in ("final", "down")):
                s.scroll = max(0, min(len(s.lines) - 1, s.scroll - 3 * step))
        return
    if b != 0 or not pressed or not act:
        return
    kind = act[0]
    if app.ann and not app.ann["active"] and not m and kind in ("inside", "afield", "colour"):
        app.ann_enter()  # a click on the editor gives it the keys again
    if kind == "toast":
        if app.toasts:
            app.toasts.pop(0)
    elif kind == "large":
        app.run("sessions.large")
    elif kind == "collapse":
        app.drawer, app.collapsed = "rail", True  # ≪ shrinks the drawer to blocks (owner, 2026-12-18)
        app.keep_visible()
    elif kind == "expand":
        app.drawer, app.collapsed = "small", False  # ≫ restores it
        app.keep_visible()
    elif kind == "palette":
        app.run("palette")
    elif kind == "links":
        app.run("links.open")
    elif kind == "annotate":
        if not m:
            app.forced = app.sel
            try:
                app.run("session.annotations")
            finally:
                app.forced = None
    elif kind == "row":
        app.focus = "session"
        app.switch(act[1])
    elif kind == "border":
        app.drag = x
    elif kind == "session":
        if app.focus == "drawer":
            app.focus = "session"  # the click is used up
    elif kind == "lrow":
        sid = act[1]
        app.large_close()
        if app.focus == "drawer":
            app.focus = "session"
        app.switch(sid)
    elif kind == "pentry":
        ents = app.palette_entries()
        if act[1] < len(ents):
            app.palette["hi"] = act[1]
            app.palette_key("enter")
    elif kind == "relay":
        app.links["hi"] = act[1]
    elif kind == "afield":
        if app.ann and app.ann["field"] != act[1]:
            if app.ann_save():
                app.ann_focus(act[1])
    elif kind == "colour":
        if app.ann and not app.ann["ro"]:
            if app.ann["field"] != 1:
                if not app.ann_save():
                    return
                app.ann_focus(1)
            app.ann["colour"] = act[1]
    elif kind == "button":
        app.confirm["focus"] = act[1]
        app.confirm_key("enter")
    elif kind == "lbutton":
        app.links["btn"] = act[1]
        app.press_links_button(act[1])
    elif kind == "kbutton":
        app.keys["btn"] = act[1]
        app.press_keys_button(act[1])
    elif kind == "fbutton":
        F = app.links["form"]
        if not F["busy"]:
            F["focus"] = len(F["fields"]) + act[1]
            app.press_form_button(act[1])


def selection(app, b, x, y, pressed, act, m, hits):
    """Select text in the session with the left button; a right-click on it
    copies it. Only the session's own cells, never the chrome; only while the
    session's program takes no mouse (its reports go to it, as today) and
    the session has the keys. Returns True when it used the report."""
    st = app.sel_text
    if st and st.get("drag"):
        if b == 32 and pressed:  # a held drag: follow it, clamped to the session
            sx, sy, sw, sh = st["rect"]
            st["b"] = (max(sx, min(sx + sw - 1, x)), max(sy, min(sy + sh - 1, y)))
        elif not pressed:
            st["drag"] = False
            if st["a"] == st["b"]:
                app.sel_text = None  # a plain click selects nothing
        return True
    s = app.cur()
    in_session = act is not None and act[0] == "session" and not m and app.focus == "session"
    if b == 2 and pressed:
        if st and in_session and s and st["sid"] == s.sid:
            app.copy_req = True
        return True
    if b == 0 and pressed and in_session and s:
        if s.takes_mouse:
            app.sel_text = None
            return False  # the program's: forwarded to it as today
        rect = next(((h[0], h[1], h[2] - h[0], h[3] - h[1]) for h in hits if h[4] == ("session",)), None)
        if rect:
            app.sel_text = dict(sid=s.sid, rect=rect, a=(x, y), b=(x, y), drag=True, sig=None)
            return True
    if b == 0 and pressed and st:
        app.sel_text = None  # a click anywhere else ends it
    return False


def main():
    if not sys.stdin.isatty():
        sys.exit("run this in a terminal")
    fd = sys.stdin.fileno()
    out = sys.stdout
    saved = termios.tcgetattr(fd)
    tty.setraw(fd)
    out.write("\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1002h\x1b[?1006h\x1b[?2004h")
    out.flush()
    query_colours(fd, out.fileno())
    W, H = os.get_terminal_size()
    app = App(W, H)
    state = {"hits": []}

    def redraw(*_):
        app.W, app.H = os.get_terminal_size()
        app.keep_visible()
        cv, ui = draw.render(app)
        state["hits"] = ui.hits
        out.write(cv.render())
        if app.clip_out:
            out.write("\x1b]52;c;" + app.clip_out + "\x07")  # the real host clipboard
            app.clip_out = None
        if app.bell_out:
            out.write("\a")
            app.bell_out = 0
        out.flush()

    signal.signal(signal.SIGWINCH, redraw)
    try:
        redraw()
        while not app.quit:
            r, _, _ = select.select([fd], [], [], 0.1)
            if r:
                data = os.read(fd, 4096)
                for ev in parse(data):
                    handle(app, ev, state["hits"])
            app.tick()
            redraw()
    finally:
        out.write("\x1b[?2004l\x1b[?1006l\x1b[?1002l\x1b[?1000l\x1b[0m\x1b[?25h\x1b[?1049l")
        out.flush()
        termios.tcsetattr(fd, termios.TCSADRAIN, saved)
