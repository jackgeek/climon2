"""PROTOTYPE: drawing every screen of the monitor in variant E's look."""
from . import app as A
from . import start
from . import seltext
from .keys import show
from .term import (BOLD, FG, HOST, ITALIC, MUTED, REV, Canvas, backdrop, bg_sgr, cut, fg_sgr, ink, mix, palette_rgb,
                   scrollbar, sgr, tail, width, wrap)

# The web view's status pills (prototype/web-view-look-1139, look.css): one
# shape everywhere; Needs attention the one solid pill; Running a quiet green
# fill; the rest coloured text. Labels the web view never draws keep the
# terminal's colour from session-status.md. (colour, kind)
WEB_STATE = {
    "Needs attention": ("yellow", "solid"),
    "Running": ("green", "quiet"),
    "Idle": ("white", "text"),
    "Disconnected": ("white", "text"),
    "Dialling": ("white", "text"),
    "Pair again": ("white", "text"),
    "Succeeded": ("green", "text"),
    "Link lost": ("red", "text"),
    "Unavailable": ("red", "text"),
    "Terminating": ("red", "text"),
    "Acknowledged": ("cyan", "text"),
    "Starting": ("bright-black", "text"),
    "Awaiting resources": ("bright-black", "text"),
    "On hold": ("bright-black", "text"),
    "Relay full": ("bright-black", "text"),
    "Removing": ("bright-black", "text"),
    "Upgrade": ("magenta", "text"),
    "Linked": ("default", "text"),
}


def state_of(label):
    if label.startswith("Failed"):
        return ("red", "text")
    return WEB_STATE.get(label, ("default", "text"))


class Ui:
    def __init__(self, app, cv):
        self.app, self.cv = app, cv
        self.chrome = app.chrome
        known = HOST["fg"] and HOST["bg"] and not app.notint
        self.colours = (HOST["fg"], HOST["bg"]) if known else None
        self.tint = mix(HOST["fg"], HOST["bg"], 0.08) if known else None
        self.strong = mix(HOST["fg"], HOST["bg"], 0.22) if known else None
        self.bright = bool(app.hl_bright and self.strong and HOST["truecolor"])
        self.line = fg_sgr(mix(HOST["fg"], HOST["bg"], 0.35)) if known and HOST["truecolor"] else "90"
        self.hits = []

    def hit(self, x, y, w, h, action, layer=0):
        self.hits.append((x, y, x + w, y + h, action, layer))

    def hl_fill(self):
        return bg_sgr(self.strong) if self.bright else REV


def pill(label):
    return f" {label} "


def pill_sgr(ui, label, bright=False):
    c, kind = state_of(label)
    if kind == "solid":
        rgb = palette_rgb(c)
        if bright and rgb and ui.colours:
            return "1;" + fg_sgr(ui.colours[1]) + ";" + bg_sgr(mix(ui.colours[0], rgb, 0.22))
        return sgr(c, bold=True, inverted=True)
    if kind == "quiet":
        rgb = palette_rgb(c)
        if ui.colours and rgb:
            quiet = mix(rgb, ui.colours[1], 0.30)
            if bright:
                quiet = mix(ui.colours[0], quiet, 0.22)
            return sgr(c) + ";" + bg_sgr(quiet)
    if bright:
        return sgr(c) + ";" + bg_sgr(ui.strong)
    return sgr(c)


def shown_colour(app, s):
    """The session's colour, or the one being picked in the annotations
    editor: the picker previews on the frame, the drawer's row and the
    band alike (owner, 2026-12-18)."""
    if s and app.ann and app.ann["sid"] == s.sid:
        return app.ann["colour"]
    return s.color if s else None


def frame_colour(s, app=None):
    c = shown_colour(app, s) if app else (s.color if s else None)
    return ink(c) if c else "bright-black"


# ---------------------------------------------------------------- layout
def layout(app):
    W, H = app.size()
    L = dict(W=W, H=H)
    L["too_small"] = H < 4 or W < 5
    L["band"] = not app.hidden_all
    L["top"] = 1 if L["band"] else 0
    form = app.shown_drawer()  # #1306
    L["form"] = form
    dw = max(12, min(W - 10, app.dwidth)) if form else 0
    if form and W - 10 < 12:
        dw = max(8, W - 10)
    if form == "rail":
        dw = RAIL_W
    L["dw"] = dw
    L["frame"] = app.chrome and H >= 8 and not app.hidden_all
    ann_h = 0
    if app.ann:
        compact = H < 16 or W - dw < 60
        ann_h = 4 if compact else 6
        if app.ann["msg"]:
            ann_h += 1
        ann_h = min(ann_h, max(1, H - L["top"] - 1))
        L["compact"] = compact
    L["ann_h"] = ann_h
    if L["frame"]:
        bottom = H - ann_h - 1
        L["fbottom"] = bottom
        L["session"] = (dw + 2, L["top"] + 2, W - dw - 4, max(0, bottom - L["top"] - 3))
    else:
        L["session"] = (dw, L["top"], W - dw, max(0, H - ann_h - L["top"]))
    L["viewport"] = (dw, L["top"], W - dw, H - L["top"])
    return L


# ---------------------------------------------------------------- the band: heading and header
def links_slot(app, s):
    """#1139 item 26: this machine, then one mark per relay; the filled mark is
    where the selected session comes from; red when its link is down; then
    the relay's name, or local."""
    if not app.relays:
        return []
    m = s.machine if s else None
    parts = [("○" if m else "●", "")]
    for r in app.relays.values():
        down = r.state not in ("Linked", "Disconnected")
        parts.append(("●" if r.name == m else "○", sgr("red") if down else ""))
    parts.append((" " + (m or "local"), ""))
    return parts


def band(ui, L):
    app, cv = ui.app, ui.cv
    W = L["W"]
    s = app.cur()
    dw = L["dw"]
    cv.fill(0, 0, W, 1)
    if dw and L["form"] == "rail":
        if app.drawer == "rail":
            cv.put(2, 0, "≫", "")  # restores the drawer to its width
            ui.hit(0, 0, dw, 1, ("expand",))
        else:
            cv.put(1, 0, "c2", BOLD)  # #1306: collapsed by the host's size; nothing to restore
        hx = dw + 1
    elif dw:
        cv.put(1, 0, "c2", BOLD)
        if app.focus == "drawer" and not app.modal():  # owner, 2026-12-27: only while the drawer has the keys
            cv.put(dw - 6, 0, "+", BOLD)
            ui.hit(dw - 7, 0, 2, 1, ("startb",))
        cv.put(dw - 4, 0, "⌕", "")
        cv.put(dw - 2, 0, "≪", "")
        ui.hit(dw - 5, 0, 3, 1, ("large",))
        ui.hit(dw - 2, 0, 2, 1, ("collapse",))
        hx = dw + 1
    else:
        hx = 1
    hint = app.palette_hint() if app.key_hints and not app.ann else ""
    slot = links_slot(app, s)
    if not s:
        cv.put(hx, 0, cut("No session selected", W - hx - 2), "")
        finish_band(ui, L)
        return
    # the bar's list: label, status, control, key mode, error, links, hint;
    # when the row cannot fit them, items drop from the end first
    st = app.status(s)
    items = [("status", [(pill(st), pill_sgr(ui, st))])]
    ctl = app.control_text(s)
    hl = history_label(app, s) if app.hist in ("B", "D") else None
    if hl and not app._snap_cue:
        ctl = "Read-only"  # #1304: the owner chose B, with D's Read-only
    if ctl:
        items.append(("control", [(ctl, "")]))
    items.append(("mode", [("Direct" if app.mode == "direct" else "Prefixed", "")]))
    if app.notice:
        items.append(("error", [(app.notice[0], sgr("yellow"))]))
    elif hl and hl["rest"] and app.hist == "D":
        items.append(("error", [(hl["rest"], sgr("yellow"))]))
    if slot:
        items.append(("links", slot))
    if hint:
        items.append(("hint", [(hint, "")]))
    lab = s.label()
    room = W - 1 - hx

    def need(its):
        return width(lab) + sum(sum(width(t) for t, _ in parts) + 2 for _, parts in its)
    # E's band shows the mockup's hint before the links slot: the links slot
    # goes first, then the error, then from the end
    for drop in ("links", "error"):
        if need(items) > room:
            items = [it for it in items if it[0] != drop]
    while items and need(items) > room:
        items.pop()
    x = hx
    lab_t = cut(lab, max(1, room - sum(sum(width(t) for t, _ in p) + 2 for _, p in items)))
    ui.hit(x, 0, width(lab_t), 1, ("annotate",))
    x = cv.put(x, 0, lab_t, sgr(ink(shown_colour(app, s)), bold=True)) + 2
    right_items = [it for it in items if it[0] in ("links", "hint")]
    for name, parts in items:
        if name in ("links", "hint"):
            continue
        for t, stl in parts:
            x = cv.put(x, 0, t, stl)
        x += 2
    rx = W - 1
    for name, parts in reversed(right_items):
        w_ = sum(width(t) for t, _ in parts)
        rx -= w_
        ui.hit(rx, 0, w_, 1, ("links",) if name == "links" else ("palette",))
        xx = rx
        for t, stl in parts:
            xx = cv.put(xx, 0, t, stl)
        rx -= 3
    finish_band(ui, L)


def finish_band(ui, L):
    if not ui.chrome or not L["frame"]:
        if ui.tint:
            ui.cv.under(0, 0, L["W"], 1, ui.tint)
        elif not ui.chrome:
            ui.cv.add(0, 0, L["W"], 1, REV)


# ---------------------------------------------------------------- the session
def session_frame(ui, L, colour):
    cv = ui.cv
    dw, W, top, bottom = L["dw"], L["W"], L["top"], L["fbottom"]
    fc = sgr(colour)
    cv.put(dw, top, "▄" * (W - dw), fc)
    cv.put(dw, bottom, "▀" * (W - dw), fc)
    for yy in range(top + 1, bottom):
        cv.put(dw, yy, "█", fc)
        cv.put(W - 1, yy, "█", fc)


def centred(cv, x, y, w, h, lines):
    y0 = y + max(0, (h - len(lines)) // 2)
    for i, (t, st) in enumerate(lines):
        t = cut(t, w)
        cv.put(x + max(0, (w - width(t)) // 2), y0 + i, t, st)


def banner(cv, x, y, w, text, style=REV):
    t = cut(" " + text + " ", w)
    cv.put(x + max(0, (w - width(t)) // 2), y, t, style)


# ---------------------------------------------------------------- #1304: labelling read-only history
# A: the web view's banner: a tinted row across the top of the history,
#    centred, over the first row (look.css .banner)
# B: a tab set into the session frame's top edge, reversed in the frame's
#    colour, as the drawer-focus cue sits in its bottom edge; covers nothing.
#    Without the frame, the same tab on the history's top row
# C: a rule after the last line of the history, in the status's colour: it
#    marks where the output stopped, and scrolls with the history
# D: nothing over the session: the band's control slot reads Read-only and
#    the error slot says Reconnecting... or why not
HIST = {"A": "web view's banner", "B": "tab in the frame", "C": "rule after the last line", "D": "band only"}


def history_label(app, s):
    """None while the session is live; else what its read-only history is."""
    if not s:
        return None
    st = app.status(s)
    if s.gone:
        return dict(status=None, rest="Session no longer exists")
    remote_down = s.machine and st in ("Link lost", "Dialling", "Disconnected")
    if s.kind == "down" or remote_down:
        r = app.relays.get(s.machine) if s.machine else None
        if r and r.state in ("Disconnected", "Pair again"):
            why = r.reason or ("the relay no longer remembers this monitor" if r.state == "Pair again"
                               else "disconnected here")
            return dict(status=st, rest="Not reconnecting: %s: %s" % (r.name, why))
        return dict(status=st, rest="Reconnecting...")
    if s.kind == "final":
        return dict(status=st, rest=None)
    return None


def hist_words(hl):
    """The words after the status: ' · Reconnecting... · read-only history'."""
    out = ""
    if hl["rest"]:
        out += (" · " if hl["status"] else "") + hl["rest"]
    if hl["status"]:
        out += " · read-only history"
    return out


def web_banner(ui, x, y, w, hl):
    cv = ui.cv
    if "parts" in hl:
        parts = hl["parts"]
    else:
        parts = ([(pill(hl["status"]), pill_sgr(ui, hl["status"]))] if hl["status"] else []) + \
                [(hist_words(hl)[1:] if hl["status"] else hist_words(hl), "")]
    if ui.tint:
        cv.fill(x, y, w, 1)
    total = sum(width(t) for t, _ in parts)
    xx = x + max(0, (w - total) // 2)
    for t, st in parts:
        t = cut(t, max(0, x + w - xx))
        xx = cv.put(xx, y, t, st)
    if ui.tint:
        cv.under(x, y, w, 1, ui.tint)
    else:
        cv.add(x, y, w, 1, REV)


def frame_tab(ui, L, hl):
    app, cv = ui.app, ui.cv
    s = app.cur()
    st = sgr(frame_colour(s, app), bold=True, inverted=True)
    text = (hl["status"] or "") + hist_words(hl)
    if L["frame"]:
        x, y, room = L["dw"] + 2, L["top"], L["W"] - L["dw"] - 4
    else:
        x, y, room = L["session"][0], L["session"][1], L["session"][2]
    cv.put(x, y, cut(" " + text + " ", room), st)


def end_rule(ui, hl, w):
    c = state_of(hl["status"])[0] if hl["status"] else "bright-black"
    col = sgr(c)
    head = [("── ", col)]
    if hl["status"]:
        head.append((hl["status"], sgr(c, bold=True)))
    head.append((hist_words(hl) + " ", col))
    used = sum(width(t) for t, _ in head)
    return head + [("─" * max(0, w - used), col)]


def session_body(ui, L):
    app, cv = ui.app, ui.cv
    sx, sy, sw, sh = L["session"]
    s = app.cur()
    if sw <= 0 or sh <= 0:
        return
    ui.hit(sx, sy, sw, sh, ("session",))
    if not app.sessions:
        centred(cv, sx, sy, sw, sh, [("No sessions to show.", ""), ("", ""), ("[ Start session ]", BOLD)])
        ui.hit(sx, sy, sw, sh, ("startb",))
        return
    if not s:
        centred(cv, sx, sy, sw, sh, [("No session selected.", "")])
        return
    if s.acquiring:
        return  # acquiring shows nothing
    if s.kind == "toolarge":
        centred(cv, sx, sy, sw, sh, [("This session's screen is too large to show here.", ""),
                                     ("It can still be used from a terminal.", "")])
        return
    if s.kind == "waiting":
        centred(cv, sx, sy, sw, sh, [("No terminal content is available.", "")])
        return
    if s.kind == "shell" and s.ctl != "here":
        text = "This session is being viewed elsewhere." if s.viewed_elsewhere else \
            "This session is not controlled here."
        centred(cv, sx, sy, sw, sh, [(text, "")])
        return
    lines = s.lines
    total = len(lines)
    start = seltext.view_start(s, sh)
    end = min(total, start + sh) if s.alt else total - s.scroll
    hl = history_label(app, s)
    if hl and app.hist == "C" and not s.alt:
        # #1304 C: a rule after the last line, part of the history: the
        # content scrolls up a row to make room for it
        lines = lines + [end_rule(ui, hl, sw)]
        total = len(lines)
        end = total - s.scroll
        start = max(0, end - sh)
    shown = lines[start:end]
    for i, line in enumerate(shown):
        x = sx
        for t, st in line:
            t = cut(t, sx + sw - x) if width(t) > sx + sw - x else t
            x = cv.put(x, sy + i, t, st)
        if s.takes_input() and start + i == total - 1 and not s.scroll:
            x = cv.put(x, sy + i, tail(s.input, max(0, sx + sw - x - 1)), "")
            if x < sx + sw:
                cv.put(x, sy + i, " ", REV)  # the cursor
    # #1304: how the read-only history is labelled, by the variant chosen
    if hl:
        if app.hist == "A":
            web_banner(ui, sx, sy, sw, hl)
        elif app.hist == "B":
            frame_tab(ui, L, hl)
    if s.cut and start == 0 and total > sh:
        if app.hist == "C":
            t = "─ Older history is not shown "
            cv.put(sx, sy, cut(t + "─" * max(0, sw - width(t)), sw), MUTED)
        elif app.hist == "A":
            web_banner(ui, sx, sy, sw, dict(parts=[("Older history is not shown", "")], status=None))
        else:
            banner(cv, sx, sy, sw, "Older history is not shown")
    if s.scroll:
        scrollbar(cv, sx + sw - 1 + (1 if L["frame"] else 0), sy, sh, total, sh, start)


# ---------------------------------------------------------------- the small drawer (variant E)
# ---------------------------------------------------------------- the collapsed drawer (≪)
# owner, 2026-12-18: ≪ shrinks the drawer, as the web view's collapses to
# circles in each session's colour; here a block in the session's colour
# holding a letter for its status, as climon1 showed one. ≫ restores it.
RAIL_W = 5
LETTER = {"Needs attention": "N", "Running": "R", "Idle": "I", "Succeeded": "S", "Acknowledged": "A",
          "Starting": "B", "Link lost": "L", "Disconnected": "D", "Terminating": "T", "Removing": "X",
          "Awaiting resources": "W", "On hold": "H", "Unavailable": "U", "Relay full": "Q", "Upgrade": "G",
          "Dialling": "L"}
DARK = {"black", "red", "blue", "magenta", "bright-black"}


def status_letter(label):
    return "F" if label.startswith("Failed") else LETTER.get(label, label[:1].upper() or "?")


def block_style(c):
    """The session's colour as the block's background; the letter black or
    white, whichever reads on it."""
    c = c or "bright-black"
    c = "bright-black" if c == "black" else c  # as ink(): black reads as bright black
    bg = str(int(FG[c]) + 10)
    rgb = palette_rgb(c)
    if rgb:
        light = (0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2]) > 140
    else:
        light = c not in DARK
    return ("30" if light else "97") + ";1;" + bg


def rail(ui, L):
    app, cv = ui.app, ui.cv
    dw = L["dw"]
    top, bottom = L["top"] + 1, L["H"]
    pitch = app.pitch()
    cv.fill(0, L["top"], dw, L["H"] - L["top"])
    cv.put(0, top - 1, "─" * dw, MUTED)
    focused = app.focus == "drawer" and not app.modal()
    for n, s in enumerate(app.sessions):
        y = top + n * pitch - app.dscroll
        if not top <= y < bottom:
            continue
        ui.hit(0, y, dw, 1, ("row", s.sid))
        fill = ui.hl_fill() if focused and s.sid == app.hi else None
        hx = (";" + fill) if fill else ""
        if fill:
            cv.put(0, y, " " * dw, fill)
        if s.sid == app.sel:
            fc = sgr(frame_colour(s, app))
            cv.put(0, y, "▶", fc + hx)
            cv.put(dw - 1, y, "◀", fc + hx)
        cv.put(1, y, " " + status_letter(app.status(s)) + " ", block_style(shown_colour(app, s)))
    more_cue(ui, L, top, bottom, pitch, 1)
    if not ui.chrome or not L["frame"]:
        if ui.tint:
            cv.under(0, top - 1, dw, bottom - top + 1, ui.tint)


def more_cue(ui, L, top, bottom, pitch, rows):
    """#1306: sessions scrolled out of the drawer above or below. A ▲ or ▼
    in the edge row, red and bold when one of them needs attention."""
    app, cv = ui.app, ui.cv
    dw = L["dw"]
    above, below = [], []
    for n, s in enumerate(app.sessions):
        y = top + n * pitch - app.dscroll
        if y < top:
            above.append(s)
        elif y >= bottom - 1:  # its first line is under the cue or past it
            below.append(s)
    for group, yy, mark in ((above, top, "▲"), (below, bottom - 1, "▼")):
        if not group:
            continue
        hot = any(app.status(s) == "Needs attention" for s in group)
        text = mark if dw <= RAIL_W else "%s %d more" % (mark, len(group))
        cv.put(0, yy, " " * dw, "")
        cv.put((dw - width(text)) // 2, yy, text, sgr("red", bold=True) if hot else MUTED)


def line_rows(ui, L):
    """#1306 variant B on a short host: one line a row on a two-line pitch,
    a rule between rows; the selected row framed like a tab, joined to the
    session's frame."""
    app, cv = ui.app, ui.cv
    dw = L["dw"]
    top, bottom = L["top"] + 1, L["H"]
    pitch = 2
    cv.fill(0, L["top"], dw, L["H"] - L["top"])
    cv.put(0, top - 1, "─" * dw, MUTED)
    focused = app.focus == "drawer" and not app.modal()
    for n, s in enumerate(app.sessions):
        y = top + n * pitch - app.dscroll
        if top <= y + 1 < bottom:
            cv.put(0, y + 1, "─" * dw, MUTED)
    for n, s in enumerate(app.sessions):
        y = top + n * pitch - app.dscroll
        if not top <= y < bottom:
            continue
        ui.hit(0, y, dw - 1, 1, ("row", s.sid))
        sel = s.sid == app.sel
        left, right = (2, dw - 3) if sel else (1, dw - 2)
        tw = right - left + 1
        fill = ui.hl_fill() if focused and s.sid == app.hi else None
        hx = (";" + fill) if fill else ""
        if fill:
            cv.put(1, y, " " * (dw - 2), fill)
        st = app.status(s)
        lab = pill(st)
        first = s.name or s.title
        cv.put(left, y, cut(first, max(1, tw - width(lab) - 1)),
               sgr(ink(shown_colour(app, s)) if app.name_colour else "default", bold=True) + hx)
        cv.put(right - width(lab) + 1, y, lab, pill_sgr(ui, st, bright=bool(fill) and fill != REV))
        if sel:
            fc = sgr(frame_colour(s, app))
            if top - 1 <= y - 1 < bottom:
                cv.put(0, y - 1, "▄" * dw, fc)
            if y + 1 < bottom:
                cv.put(0, y + 1, "▀" * dw, fc)
            cv.put(0, y, "█", fc)
            cv.put(dw - 1, y, "█", fc)
    more_cue(ui, L, top, bottom, pitch, 1)
    ui.hit(dw - 1, L["top"], 2, L["H"] - L["top"], ("border",), layer=0)
    if not ui.chrome or not L["frame"]:
        if ui.tint:
            cv.under(0, top - 1, dw, bottom - top + 1, ui.tint)


def drawer(ui, L):
    """Three lines a row on a four-line pitch, a rule between rows, the
    selected row framed in its colour like a tab joined to the session's
    frame, the highlight only while the drawer has the keys."""
    app, cv = ui.app, ui.cv
    if L["form"] == "rail":
        return rail(ui, L)
    if L["form"] == "line":
        return line_rows(ui, L)
    dw = L["dw"]
    top, bottom = L["top"] + 1, L["H"]
    pitch = 4
    scroll = app.dscroll
    cv.fill(0, L["top"], dw, L["H"] - L["top"])
    cv.put(0, top - 1, "─" * dw, MUTED)
    for n, s in enumerate(app.sessions):
        y = top + n * pitch - scroll
        if top <= y + 3 < bottom:
            cv.put(0, y + 3, "─" * dw, MUTED)
    focused = app.focus == "drawer" and not app.modal()
    for n, s in enumerate(app.sessions):
        y = top + n * pitch - scroll
        if y + 3 < top or y >= bottom:
            continue
        ui.hit(0, max(top, y), dw - 1, min(3, bottom - y), ("row", s.sid))
        sel = s.sid == app.sel
        hl = focused and s.sid == app.hi
        left, right = (2, dw - 3) if sel else (1, dw - 2)
        tw = right - left + 1
        fill = None
        if hl:
            fill = ui.hl_fill()
            for k in range(3):
                if top <= y + k < bottom:
                    cv.put(1, y + k, " " * (dw - 2), fill)
        hx = (";" + fill) if fill else ""
        st = app.status(s)
        lab = pill(st)
        lw = width(lab)
        first = s.name or s.title
        first_style = sgr(ink(shown_colour(app, s)) if app.name_colour else "default", bold=True)
        if top <= y < bottom:
            cv.put(left, y, cut(first, tw - lw - 1), first_style + hx)
            cv.put(right - lw + 1, y, lab, pill_sgr(ui, st, bright=bool(fill) and fill != REV))
        if top <= y + 2 < bottom:
            machine = s.machine or ""
            title = s.title if s.name else ""
            if machine:
                m = cut(machine, max(4, tw - (width(title) + 1 if title else 0)))
                cv.put(right - width(m) + 1, y + 2, m, sgr("bright-black") + hx)
                title = cut(title, tw - width(m) - 1) if title else ""
            else:
                title = cut(title, tw)
            if title:
                cv.put(left, y + 2, title, sgr("default", bold=sel) + hx)
        if sel:
            fc = sgr(frame_colour(s, app))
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
    more_cue(ui, L, top, bottom, pitch, 3)
    ui.hit(dw - 1, L["top"], 2, L["H"] - L["top"], ("border",), layer=0)
    if not ui.chrome or not L["frame"]:
        if ui.tint:
            cv.under(0, top - 1, dw, bottom - top + 1, ui.tint)
        else:
            for yy in range(top - 1, bottom):
                if cv.cells[yy][dw - 1][0] == " ":
                    cv.put(dw - 1, yy, "│", MUTED)


# ---------------------------------------------------------------- panels (E style)
def panel(ui, x, y, w, h, title, layer=1):
    """A modal panel as the web view draws its dialogs (owner, 2026-12-18):
    one gray line with rounded corners round a tinted box, never the
    session's colour; the title sits in the top edge. With chrome off no
    line, on the drawer tint."""
    cv = ui.cv
    cv.fill(x, y, w, h)
    ui.hit(x, y, w, h, ("inside",), layer)
    ui.box = (x, y, w, h)
    if ui.chrome:
        b = ui.line
        cv.put(x, y, "╭" + "─" * (w - 2) + "╮", b)
        cv.put(x, y + h - 1, "╰" + "─" * (w - 2) + "╯", b)
        for yy in range(y + 1, y + h - 1):
            cv.put(x, yy, "│", b)
            cv.put(x + w - 1, yy, "│", b)
        if title:
            cv.put(x + 2, y, " " + cut(title, w - 6) + " ", BOLD)
        return x + 2, y + 1, w - 4, h - 2
    ix, iy, iw, ih = x + 1, y, w - 2, h
    if title:
        cv.put(ix, iy, cut(title, iw), BOLD)
        iy, ih = iy + 1, ih - 1
    return ix, iy, iw, ih


# The most cells a dialog takes across, however wide the host (owner,
# 2026-12-18): the web view caps its dialogs (600 px, the sessions list
# 900 px); these are about that at its font, widened where a table needs it
MAX_W = {"palette": 72, "links": 92, "keys": 96, "large": 110}


def centre_y(L, h):
    """Dialogs sit in the middle of the screen (owner, 2026-12-18), never
    over the band."""
    return max(L["top"], (L["H"] - h) // 2)


def finish_panel(ui, x, y, w, h):
    if ui.tint:
        ui.cv.under(x, y, w, h, ui.tint)
    elif not ui.chrome:
        ui.cv.put(x, y + h - 1, "─" * w, MUTED)


def prule(ui, y):
    """A rule across the open panel, joined to its line."""
    x, _, w, _ = ui.box
    if ui.chrome:
        ui.cv.put(x, y, "├" + "─" * (w - 2) + "┤", ui.line)
    else:
        ui.cv.put(x + 1, y, "─" * (w - 2), MUTED)


def buttons(ui, x, y, items, focus, act, layer, limit=None):
    """A row of buttons, [ Label ], from x; the focused one bold on the
    highlight. items: (label, key, kind); kind "danger" is red, "pri" bold.
    Too wide for `limit`: the key letters go, then the buttons that do not
    fit. Returns the x after the last."""
    cv = ui.cv
    if limit is not None and x + buttons_width(items) > limit:
        items = [(l, "", k) for l, _, k in items]
    for i, (label, key, kind) in enumerate(items):
        if limit is not None and x + width(label) + 4 + (width(key) + 1 if key else 0) > limit:
            break
        foc = i == focus
        fill = ui.hl_fill() if foc else None
        hx = (";" + fill) if fill else ""
        st = {"danger": sgr("red"), "pri": BOLD}.get(kind, "")
        if foc:
            st = (st + ";1" if st else "1") + hx
        start = x
        x = cv.put(x, y, "[ ", (BOLD + hx) if foc else MUTED)
        if key:
            x = cv.put(x, y, key + " ", (MUTED + hx) if foc else MUTED)
        x = cv.put(x, y, label, st)
        x = cv.put(x, y, " ]", (BOLD + hx) if foc else MUTED)
        ui.hit(start, y, x - start, 1, (act, i), layer=layer)
        x += 2
    return x - 2


def buttons_width(items):
    return sum(width(l) + 4 + (width(k) + 1 if k else 0) + 2 for l, k, _ in items) - 2


def rule(ui, x, y, w):
    ui.cv.put(x, y, "─" * w, MUTED)


def field(cv, x, y, w, text, cur=None, focused=False, style="", mask=False):
    """A one-line field: [ text ] with the cursor shown while focused."""
    br = BOLD if focused else MUTED
    cv.put(x, y, "[ ", br)
    cv.put(x + w - 2, y, " ]", br)
    inner = w - 4
    shown = "•" * len(text) if mask else text
    if cur is None:
        cur = len(shown)
    before = tail(shown[:cur], max(0, inner - 1))
    after = shown[cur:]
    xx = cv.put(x + 2, y, before, style)
    if focused:
        ch = after[:1] or " "
        cv.put(xx, y, ch, REV)
        xx += width(ch)
        after = after[1:]
    room = x + 2 + inner - xx
    if room > 0:
        cv.put(xx, y, cut(after, room), style)


def placeholder(cv, x, y, text):
    cv.put(x, y, text, ITALIC)


# ---------------------------------------------------------------- the large drawer
def large(ui, L):
    app, cv = ui.app, ui.cv
    W, H = L["W"], L["H"]
    top = L["top"]
    lw = min(MAX_W["large"], max(L["dw"], W * 80 // 100, min(W, 40)))
    x, y, w, h = 0, top, min(W, lw), H - top
    ix, iy, iw, ih = panel(ui, x, y, w, h, "Sessions", layer=2)
    Lg = app.large
    cv.put(ix, iy, "Search ", "")
    if Lg["q"]:
        field(cv, ix + 7, iy, iw - 7, Lg["q"], Lg["cur"], True)
    else:
        cv.put(ix + 7, iy, "[ ", BOLD)
        cv.put(ix + 9, iy, " ", REV)
        placeholder(cv, ix + 10, iy, "Type to search sessions")
        cv.put(ix + iw - 2, iy, " ]", BOLD)
    prule(ui, iy + 1)
    rows = app.large_rows()
    list_y = iy + 2
    # the web view's split (owner, 2026-12-18): the list above, the
    # highlighted session's annotations below it, then the links strip;
    # the annotations go first when the host is short
    # the pane is the web view's (#1286): 30% of the split, its rule
    # included, at least 5 rows; dropped when the list would get under 6
    pane = max(5, (ih - 4) * 3 // 10) if ih - 4 >= 11 else 0
    list_h = ih - 4 - pane  # the rule above the strip, the strip
    lw_list = iw
    # columns (#1286): name (up to 24 cells), title, machine (while a relay is
    # remembered, up to 16), status; 2-cell gaps as the web view's 20 px, 1
    # under 80 cells inside; then the machine goes, then name • title merge
    g = 2 if lw_list >= 80 else 1
    statw = max([width(pill(app.status(r))) for r in rows] + [8])
    namew = min(24, max([width(r.name or "") for r in rows] + [4])) + g
    machw = (min(16, max([width(r.machine or "") for r in rows] + [5])) + g) if app.relays else 0
    titlew = lw_list - 2 - namew - machw - statw - g
    if titlew < 10 and machw:
        machw = 0
        titlew = lw_list - 2 - namew - statw - g
    merged = titlew < 10  # too narrow for a name column: name • title in one
    if merged:
        namew = 0
        titlew = lw_list - 2 - statw - g
    ids = [r.sid for r in rows]
    hi = Lg["hi"]
    if hi in ids and Lg.get("seen") != (hi, Lg["q"]):
        Lg["seen"] = (hi, Lg["q"])
        i = ids.index(hi)
        if i < Lg["scroll"]:
            Lg["scroll"] = i
        if i >= Lg["scroll"] + list_h:
            Lg["scroll"] = i - list_h + 1
    Lg["scroll"] = max(0, min(Lg["scroll"], max(0, len(rows) - list_h)))
    Lg["list_h"] = list_h
    for n, r in enumerate(rows[Lg["scroll"]:Lg["scroll"] + list_h]):
        yy = list_y + n
        h_ = r.sid == hi
        fill = ui.hl_fill() if h_ else None
        hx = (";" + fill) if fill else ""
        if fill:
            cv.put(ix, yy, " " * lw_list, fill)
        ui.hit(ix, yy, lw_list, 1, ("lrow", r.sid), layer=2)
        if r.sid == app.sel:
            cv.put(ix, yy, "▶", sgr(frame_colour(r)) + hx)
        xx = ix + 2
        nst = sgr(ink(r.color) if app.name_colour else "default", bold=True) + hx
        if merged:
            if r.name:
                e = cv.put(xx, yy, cut(r.name, titlew), nst)
                cv.put(e, yy, cut(" • " + r.title, max(0, xx + titlew - e)), sgr("default", bold=r.sid == app.sel) + hx)
            else:
                cv.put(xx, yy, cut(r.title, titlew), sgr("default", bold=r.sid == app.sel) + hx)
        else:
            if r.name:
                cv.put(xx, yy, cut(r.name, namew - g), nst)
            cv.put(xx + namew, yy, cut(r.title, titlew), sgr("default", bold=r.sid == app.sel) + hx)
        if machw:
            cv.put(xx + namew + titlew + g, yy, cut(r.machine or "", machw - g), sgr("bright-black") + hx)
        st = app.status(r)
        cv.put(ix + lw_list - statw, yy, pill(st),  # left-aligned in its column (#1286)
                pill_sgr(ui, st, bright=bool(fill) and fill != REV))
    if not rows:
        placeholder(cv, ix + 2, list_y, "No session matches")
    if len(rows) > list_h:
        scrollbar(cv, ix + lw_list, list_y, list_h, len(rows), list_h, Lg["scroll"])
    if pane:
        py = list_y + list_h
        prule(ui, py)
        t = app.by(hi)
        if t:
            cv.put(ix, py + 1, "Name", BOLD)
            if t.name:
                cv.put(ix + 8, py + 1, cut(t.name, iw - 8 - 22), sgr(ink(t.color), bold=True))
            else:
                cv.put(ix + 8, py + 1, "Unnamed", ITALIC)
            cname = "none" if not t.color else t.color.replace("-", " ")
            cx = ix + iw - width(cname)
            cv.put(cx - 8, py + 1, "Colour", BOLD)
            cv.put(cx, py + 1, cname, sgr(ink(t.color)) if t.color else ITALIC)
            room = pane - 3
            cv.put(ix, py + 2, "Note", BOLD)
            if not t.annotations:
                for k, ln in enumerate(wrap("This session's daemon cannot store a name, colour or note.", iw - 8)[:room + 1]):
                    cv.put(ix + 8, py + 2 + k, ln, "")
            elif t.note:
                lines = []
                for para in t.note.split("\n"):
                    lines += wrap(para, iw - 8) or [""]
                for k, ln in enumerate(lines[:room + 1]):
                    last = k == room and len(lines) > room + 1
                    cv.put(ix + 8, py + 2 + k, cut(ln + ("…" if last else ""), iw - 8), "")
            else:
                cv.put(ix + 8, py + 2, "No note", ITALIC)
    # the links strip, last
    prule(ui, list_y + list_h + pane)
    xx = ix
    sy = list_y + list_h + pane + 1
    if app.relays:
        xx = cv.put(xx, sy, "Links ", BOLD)
        for r in app.relays.values():
            xx = cv.put(xx, sy, r.name + " ", "")
            xx = cv.put(xx, sy, r.state, pill_sgr(ui, r.state) if r.state != "Linked" else "")
            if r.state not in ("Linked",) and r.reason:
                xx = cv.put(xx, sy, cut(": %s, %s" % (r.reason, r.next) if r.next else ": " + r.reason,
                                        max(0, ix + iw - xx)), "")
            xx += 3
    finish_panel(ui, x, y, w, h)


# ---------------------------------------------------------------- annotations editor (E, under the session)
ANN_COL = 24  # the Name and Colour column's width

def annotations(ui, L):
    app, cv = ui.app, ui.cv
    a = app.ann
    s = app.by(a["sid"])
    W, H = L["W"], L["H"]
    dw = L["dw"] if L["W"] - L["dw"] >= 40 else 0  # narrow: the editor takes the full width
    ah = L["ann_h"]
    y = H - ah
    x = dw + 2
    w = W - dw - 2
    cv.fill(dw, y, W - dw, ah)
    ui.hit(dw, y, W - dw, ah, ("inside",), layer=2)
    colour = a["colour"]
    name_style = sgr(ink(colour), bold=True)
    # an inactive editor (the keys went back to the session) shows no
    # focused field and no cursor (owner, 2026-12-18)
    f = a["field"] if a["active"] else -1
    ro = bool(a["ro"])
    changed = f >= 0 and app.ann_value(f) != a["at_focus"]
    keep = []
    if not L.get("compact"):
        cv.put(x, y, "Annotations", BOLD)
        cv.put(x + 13, y, cut(s.label() if s else "", w - 13 - 22), sgr(ink(colour), bold=True))
        if changed and not ro:
            hint = "Ctrl+R: Revert field"
            cv.put(W - 2 - width(hint), y, hint, "")
        # the Name and Colour column: room for "Colour" and the longest
        # colour name ("bright magenta") with a clear gap between them
        col = ANN_COL
        nx = x + col + 2
        cv.put(x, y + 1, "Name", BOLD if f == 0 else "")
        cv.put(nx, y + 1, "Note", BOLD if f == 2 else "")
        field(cv, x, y + 2, col, a["name"], a["name_cur"], f == 0 and not ro, name_style)
        ui.hit(x, y + 2, col, 1, ("afield", 0), layer=2)
        keep.append((x, y + 2, col, 1) if f == 0 else None)
        cv.put(x, y + 3, "Colour", BOLD if f == 1 else "")
        cname = "none" if not colour else colour.replace("-", " ")
        cv.put(x + col - width(cname), y + 3, cname, "")
        picker(ui, x, y + 4, a, f == 1 and not ro)
        note_rows = 4
        nw = W - 1 - nx  # the scroll bar takes the last cell
        note_box(ui, nx, y + 2, nw, note_rows, a, f == 2 and not ro)
        msg_y = y + 6
    else:
        # a small host: one row each, labels inline, the note one line
        cv.put(x, y, "Name", BOLD if f == 0 else "")
        fw = max(8, min(22, w - 9))
        field(cv, x + 7, y, fw, a["name"], a["name_cur"], f == 0 and not ro, name_style)
        ui.hit(x + 7, y, fw, 1, ("afield", 0), layer=2)
        cname = "none" if not colour else colour.replace("-", " ")
        if x + 7 + fw + 2 + width(cname) < W:
            cv.put(x + 7 + fw + 2, y, cname, "")
        cv.put(x, y + 1, "Colour", BOLD if f == 1 else "")
        picker(ui, x + 6, y + 1, a, f == 1 and not ro)
        cv.put(x, y + 3, "Note", BOLD if f == 2 else "")
        note_box(ui, x + 7, y + 3, max(6, W - 1 - x - 7), 1, a, f == 2 and not ro)
        msg_y = y + 4
    if a["msg"] and msg_y < H:
        style = sgr("yellow") if not a["ro"] else ""
        cv.put(x, msg_y, cut(a["msg"], w - 2), style)
    if not ui.chrome or not L["frame"]:
        if ui.tint:
            cv.under(dw, y, W - dw, ah, ui.tint)
        else:
            cv.put(dw, y - 1, "─" * (W - dw), MUTED)


def picker(ui, x, y, a, focused):
    cv = ui.cv
    for k, c in enumerate(A.PICK_ROW1):
        px = x + 1 + 2 * k
        cv.put(px, y, "∅" if c is None else "█", "" if c is None else sgr(c))
        ui.hit(px, y, 1, 1, ("colour", c), layer=2)
        if c == a["colour"]:
            br = BOLD if focused else ""
            cv.put(px - 1, y, "[", br)
            cv.put(px + 1, y, "]", br)
    for k, c in enumerate(A.PICK_ROW2[1:]):
        px = x + 3 + 2 * k
        cv.put(px, y + 1, "█", sgr(c))
        ui.hit(px, y + 1, 1, 1, ("colour", c), layer=2)
        if c == a["colour"]:
            br = BOLD if focused else ""
            cv.put(px - 1, y + 1, "[", br)
            cv.put(px + 1, y + 1, "]", br)
    ui.hit(x, y, 18, 2, ("afield", 1), layer=1)


def note_box(ui, nx, y, nw, rows, a, focused):
    cv = ui.cv
    app = ui.app
    inner = nw - 4
    lines = []
    for para in a["note"].split("\n"):
        lines.append(para)
    _, (cl, cc) = app.ann_lines()
    sc = a["note_scroll"]
    if focused:
        if cl < sc:
            sc = cl
        if cl >= sc + rows:
            sc = cl - rows + 1
    sc = max(0, min(sc, max(0, len(lines) - rows)))
    a["note_scroll"] = sc
    ui.hit(nx, y, nw, rows, ("afield", 2), layer=2)
    br = BOLD if focused else MUTED
    for k in range(rows):
        li = sc + k
        cv.put(nx, y + k, "[ ", br)
        cv.put(nx + nw - 2, y + k, " ]", br)
        if li < len(lines):
            text = lines[li]
            if focused and li == cl:
                before = tail(text[:cc], max(0, inner - 1))
                xx = cv.put(nx + 2, y + k, before, "")
                ch = text[cc:cc + 1] or " "
                cv.put(xx, y + k, ch, REV)
                cv.put(xx + width(ch), y + k, cut(text[cc + 1:], max(0, nx + 2 + inner - xx - width(ch))), "")
            else:
                cv.put(nx + 2, y + k, cut(text, inner), "")
    scrollbar(cv, nx + nw, y, rows, max(len(lines), rows), rows, sc)


# ---------------------------------------------------------------- the command palette
def palette(ui, L):
    app, cv = ui.app, ui.cv
    W, H = L["W"], L["H"]
    P = app.palette
    ents = app.palette_entries()
    n = min(12, len(ents))
    w = min(MAX_W["palette"], max(30, W * 60 // 100))
    w = min(w, W)
    h = n + 2 + (2 if ui.chrome else 0)
    h = min(h, H - L["top"])
    x = (W - w) // 2
    # centred on its height with every command listed, so its field stays
    # put while the list shrinks to the matches
    full = min(12, len(A.ORDER))
    y = centre_y(L, min(full + 2 + (2 if ui.chrome else 0), H - L["top"]))
    # the web view's palette: no title, the field at the top (owner, 2026-12-18)
    ix, iy, iw, ih = panel(ui, x, y, w, h, None, layer=3)
    field(cv, ix, iy, iw, P["q"], P["cur"], True) if P["q"] else (
        cv.put(ix, iy, "[ ", BOLD), cv.put(ix + 2, iy, " ", REV), placeholder(cv, ix + 3, iy, "Type a command"),
        cv.put(ix + iw - 2, iy, " ]", BOLD))
    ui.keep = (ix, iy, iw, 1)
    prule(ui, iy + 1)
    list_h = ih - 2
    hi = P["hi"]
    if hi < P.get("scroll", 0):
        P["scroll"] = hi
    if hi >= P.get("scroll", 0) + list_h:
        P["scroll"] = hi - list_h + 1
    sc = P.get("scroll", 0)
    bar = len(ents) > list_h
    lw = iw - (1 if bar else 0)  # a gap before the bar, which takes the padding
    for k, (cid, name, idx, _) in enumerate(ents[sc:sc + list_h]):
        yy = iy + 2 + k
        why = app.unavailable(cid)
        hl = sc + k == hi
        fill = ui.hl_fill() if hl else None
        hx = (";" + fill) if fill else ""
        if fill:
            cv.put(ix, yy, " " * lw, fill)
        ui.hit(ix, yy, lw, 1, ("pentry", sc + k), layer=3)
        base = ITALIC if why and not app.opens_links(cid) else ""  # one that opens the links dialog can be chosen
        if app.opens_links(cid):
            # choosing it opens the links dialog: its key, not a reason
            why, right = "", (app.keys_of(cid) + " in the dialog" if app.bindings[cid] else "")
        else:
            right = why or app.keys_of(cid)
        nmax = lw - width(right) - 2
        for i, ch in enumerate(cut(name, nmax)):
            st = (sgr("yellow", bold=True) if i in idx else base) if not why else base
            cv.put(ix + i, yy, ch, (st + hx) if st else (fill or ""))
        cv.put(ix + lw - width(right), yy, right, (base + hx) if base else (fill or ""))
    if not ents:
        placeholder(cv, ix, iy + 2, "No command matches")
    if bar:
        scrollbar(cv, ix + iw if ui.chrome else ix + iw - 1, iy + 2, list_h, len(ents), list_h, sc)
    finish_panel(ui, x, y, w, h)


# ---------------------------------------------------------------- key bindings screen
def keys_screen(ui, L):
    app, cv = ui.app, ui.cv
    W, H = L["W"], L["H"]
    K = app.keys
    rows = app.key_rows()
    # its size from every row, so it stays put while the search filters
    w = min(W, MAX_W["keys"], max(40, W * 80 // 100))
    h = min(len(app.key_rows(every=True)) + 7 + (1 if ui.chrome else 0), H - L["top"] - (0 if H < 10 else 1),
            max(12, H * 80 // 100))  # as the web view's dialogs, at most 80% of the height
    x = (W - w) // 2
    y = centre_y(L, h)
    ix, iy, iw, ih = panel(ui, x, y, w, h, "Key bindings · Legacy keys · Prefix %s" % show(A.PREFIX), layer=2)
    # the search, as the palette's (owner, 2026-12-18)
    searching = K["btn"] is None and not K["capture"]
    if K["q"]:
        field(cv, ix, iy, iw, K["q"], K["cur"], searching)
    else:
        cv.put(ix, iy, "[ ", BOLD if searching else MUTED)
        if searching:
            cv.put(ix + 2, iy, " ", REV)
        placeholder(cv, ix + 3, iy, "Type to search commands")
        cv.put(ix + iw - 2, iy, " ]", BOLD if searching else MUTED)
    if searching:
        ui.keep = (ix, iy, iw, 1)
    prule(ui, iy + 1)
    c1 = max(width(app.name_of(c[0])) for c in A.COMMANDS) + 2
    src = 9
    c2 = (iw - 1 - c1 - src) // 2
    c3 = iw - 1 - c1 - src - c2
    cv.put(ix, iy + 2, "Command".ljust(c1) + "Direct".ljust(c2) + "Prefixed".ljust(c3) + "Source", BOLD)
    list_y, list_h = iy + 3, ih - 5
    sel = app.key_sel()
    flat = next((i for i, r in enumerate(rows) if r[1] == sel), 0)
    sc = K["scroll"]
    if flat < sc:
        sc = max(0, flat - 1)
    if flat >= sc + list_h:
        sc = flat - list_h + 1
    sc = max(0, min(sc, max(0, len(rows) - list_h)))
    K["scroll"] = sc
    lw = iw - 1
    # headings brighter than the rows (owner, 2026-12-18): bold bright
    # white on a band between the tint and the highlight
    band = bg_sgr(mix(HOST["fg"], HOST["bg"], 0.15)) if ui.colours and HOST["truecolor"] else None
    head_st = sgr("bright-white", bold=True) + ((";" + band) if band else ";4")
    for k, (head, cid) in enumerate(rows[sc:sc + list_h]):
        yy = list_y + k
        if head:
            cv.put(ix, yy, " " * lw if band else "", head_st)
            cv.put(ix, yy, head, head_st)
            continue
        hl = cid == sel
        fill = ui.hl_fill() if hl else None
        hx = (";" + fill) if fill else ""
        if fill:
            cv.put(ix, yy, " " * lw, fill)
        d = ", ".join(spell_mode(app, b, "direct") for b in app.bindings[cid][:2]) or "-"
        p = ", ".join(spell_mode(app, b, "prefixed") for b in app.bindings[cid][:2]) or "-"
        mark = " ⁺" if any(b in ("alt+down", "alt+up") for b in app.bindings[cid]) else ""
        idx = app.key_match(cid)
        for i, ch in enumerate(app.name_of(cid)):
            cv.put(ix + i, yy, ch, (sgr("yellow", bold=True) + hx) if i in idx else (fill or ""))
        rest = cut(d + mark, c2 - 1).ljust(c2) + cut(p, c3 - 1).ljust(c3) + app.source(cid)
        cv.put(ix + c1, yy, cut(rest, lw - c1), fill or "")
    if not rows:
        placeholder(cv, ix, list_y, "No command matches")
    scrollbar(cv, ix + iw if ui.chrome else ix + iw - 1, list_y, list_h, len(rows), list_h, sc)
    by = iy + ih - 1
    my = by - 1
    if K["capture"]:
        text = "Press the new key for %s · Esc cancels" % app.name_of(sel)
        if K["msg"]:
            text = K["msg"] + " · press another key"
        cv.put(ix, my, cut(text, iw), sgr("yellow", bold=True))
        ui.keep = (ix, my, iw, 1)
    elif K["msg"]:
        cv.put(ix, my, cut(K["msg"], iw), sgr("yellow"))
    elif sel:
        alt = any(b.startswith("alt+") for b in app.bindings[sel])
        full = ", ".join(app.spell(b) for b in app.bindings[sel]) or "No key"
        text = full + ("   ⁺ Alt with an arrow: may not work on macOS unless Option sends Alt" if alt else "")
        cv.put(ix, my, cut(text, iw), "")
    items = [(l, k if app.key_hints else "", kind) for l, k, kind in app.KEY_BUTTONS]
    buttons(ui, ix, by, items, K["btn"], "kbutton", 2, ix + iw)
    finish_panel(ui, x, y, w, h)


def spell_mode(app, b, mode):
    was = app.mode
    app.mode = mode
    try:
        return app.spell(b)
    finally:
        app.mode = was


# ---------------------------------------------------------------- links dialog
def links_dialog(ui, L):
    app, cv = ui.app, ui.cv
    W, H = L["W"], L["H"]
    Lk = app.links
    rs = app.relay_list()
    w = min(W, MAX_W["links"], max(40, W * 80 // 100))
    x = (W - w) // 2
    F = Lk["form"]
    if F:
        body = len(F["fields"]) * 2 + 3 + (2 if F["kind"] == "name" else 0)
    else:
        body = max(1, len(rs)) + 1 + 2 + (1 if Lk["msg"] else 0) + 2
    h = min(body + 1 + (1 if ui.chrome else 0), H - L["top"] - (0 if H < 10 else 1))
    y = centre_y(L, h)
    ix, iy, iw, ih = panel(ui, x, y, w, h, "Links", layer=2)
    if F:
        return links_form(ui, L, F, ix, iy, iw, ih, x, y, w, h)
    cols = [("NAME", 12), ("STATE", 13), ("VERSION", 10), ("ADDRESS", 22), ("LAST LINKED", 12)]
    xx = ix
    for t, cw_ in cols:
        cv.put(xx, iy, t, BOLD)
        xx += cw_
    table_h = max(1, ih - 5 - (1 if Lk["msg"] else 0))
    if not rs:
        for k, ln in enumerate(wrap("A relay offers another machine's sessions here. To pair one, run c2 relay "
                                    "on the other machine and press p there for a PIN, then press P here.", iw)[:table_h]):
            cv.put(ix, iy + 1 + k, ln, "")
    sc = Lk["scroll"]
    if Lk["hi"] < sc:
        sc = Lk["hi"]
    if Lk["hi"] >= sc + table_h:
        sc = Lk["hi"] - table_h + 1
    Lk["scroll"] = sc
    lw = iw - (1 if len(rs) > table_h else 0)
    for k, r in enumerate(rs[sc:sc + table_h]):
        yy = iy + 1 + k
        hl = sc + k == Lk["hi"]
        fill = ui.hl_fill() if hl else None
        hx = (";" + fill) if fill else ""
        if fill:
            cv.put(ix, yy, " " * lw, fill)
        ui.hit(ix, yy, lw, 1, ("relay", sc + k), layer=2)
        xx = ix
        vals = [r.name, None, r.version, r.addr, r.last]
        for (t, cw_), v in zip(cols, vals):
            if v is None:
                st = (pill_sgr(ui, r.state, bright=bool(fill) and fill != REV) if r.state != "Linked"
                      else (fill or ""))
                cv.put(xx, yy, cut(r.state, cw_ - 1), st)
            else:
                cv.put(xx, yy, cut(v, cw_ - 1), fill or "")
            xx += cw_
    if len(rs) > table_h:
        scrollbar(cv, ix + iw - 1, iy + 1, table_h, len(rs), table_h, sc)
    yy = iy + 1 + table_h
    prule(ui, yy)
    r = app.relay_hi()
    if r:
        detail = "Fingerprint %s · paired %s" % (r.fp, r.paired)
        if r.state not in ("Linked",) and r.reason:
            detail += " · %s: %s" % (r.state, r.reason) + (", " + r.next if r.next else "")
        cv.put(ix, yy + 1, cut(detail, iw), "")
    yy += 2
    if Lk["msg"]:
        cv.put(ix, yy, cut(Lk["msg"], iw), sgr("yellow"))
        yy += 1
    # the web view's buttons (owner, 2026-12-18): Tab takes the focus to
    # them, Space or Enter presses one; their letters still work
    prule(ui, yy)
    items = [(word, key if app.key_hints else "", kind) for _, word, key, kind in app.links_buttons()]
    buttons(ui, ix, yy + 1, items, Lk.get("btn"), "lbutton", 2, ix + iw)
    finish_panel(ui, x, y, w, h)


def links_form(ui, L, F, ix, iy, iw, ih, x, y, w, h):
    cv = ui.cv
    title = {"pair": "Pair again with %s" % F.get("relay") if F.get("again") else "Pair a relay",
             "edit": "Edit %s" % F.get("relay"), "name": "Name the new relay"}[F["kind"]]
    cv.put(ix, iy, title, BOLD)
    yy = iy + 1
    if F["kind"] == "name":
        cv.put(ix, yy, "Compare with the relay's screen: fingerprint %s" % F["fp"], "")
        yy += 2
    n = len(F["fields"])
    for i, (lab, val) in enumerate(F["fields"]):
        focused = i == F["focus"] and not F["busy"]
        if F.get("again") and lab == "Address":
            cv.put(ix, yy, "Address".ljust(9) + val, "")
        else:
            cv.put(ix, yy, lab.ljust(9), BOLD if focused else "")
            field(cv, ix + 9, yy, min(40, iw - 9), val, F["cur"][i], focused, mask=(lab == "PIN"))
            if focused:
                ui.keep = (ix + 9, yy, min(40, iw - 9), 1)
        yy += 2
    if F["busy"]:
        cv.put(ix, yy, "Pairing… every key but exit waits until it ends", sgr("cyan"))
    elif F["msg"]:
        cv.put(ix, yy, cut(F["msg"], iw), sgr("yellow"))
    items = [(b, "", k) for b, k in ui.app.form_buttons()]
    foc = F["focus"] - n if F["focus"] >= n and not F["busy"] else None
    buttons(ui, ix + iw - buttons_width(items), iy + ih - 1, items, foc, "fbutton", 2)
    finish_panel(ui, x, y, w, h)


# ---------------------------------------------------------------- confirmation
def confirmation(ui, L):
    app, cv = ui.app, ui.cv
    W, H = L["W"], L["H"]
    C = app.confirm
    items = [(b, "", "danger" if i == len(C["buttons"]) - 1 and i else "") for i, b in enumerate(C["buttons"])]
    need = max([width(C["title"])] + [width(b) for b in C["body"]] + [buttons_width(items)]) + 6
    w = min(W, max(36, need))
    h = min(H, len(C["body"]) + 4 + (2 if ui.chrome else 0))
    x = (W - w) // 2
    y = max(0, (H - h) // 2)  # the confirmation: over the band too, if it must
    ix, iy, iw, ih = panel(ui, x, y, w, h, None, layer=4)
    cv.put(ix, iy, cut(C["title"], iw), BOLD)
    for k, ln in enumerate(C["body"]):
        cv.put(ix, iy + 2 + k, cut(ln, iw), "")
    buttons(ui, ix + iw - buttons_width(items), iy + ih - 1, items, C["focus"], "button", 4)
    ui.confirm_box = (x, y, w, h)
    finish_panel(ui, x, y, w, h)


# ---------------------------------------------------------------- toasts
def toasts(ui, L):
    app, cv = ui.app, ui.cv
    if not app.toasts:
        return None
    t = app.toasts[0]
    vx, vy, vw, vh = L["viewport"]
    text_w = sum(width(p[0]) for p in t["parts"])
    w = min(text_w + 4, max(10, vw * 40 // 100))
    mr, mc = 1, 2
    while vw < w + 2 * mc and mc > 0:
        mc -= 1
    while vh < 3 + 2 * mr and mr > 0:
        mr -= 1
    if vw < w or vh < 3:
        return None
    x = vx + vw - w - mc
    y = vy + vh - 3 - mr
    keeps = [k for k in (getattr(ui, "keep", None), getattr(ui, "confirm_box", None)) if k]

    def clash(yy):
        for kx, ky, kw, kh in keeps:
            if x < kx + kw and kx < x + w and yy < ky + kh and ky < yy + 3:
                return True
        return False
    while clash(y) and y > vy:
        y -= 1
    if clash(y):
        return None
    b = sgr(t["colour"])
    cv.fill(x, y, w, 3)
    cv.put(x, y, "╭" + "─" * (w - 2) + "╮", b)
    cv.put(x, y + 1, "│", b)
    cv.put(x + w - 1, y + 1, "│", b)
    cv.put(x, y + 2, "╰" + "─" * (w - 2) + "╯", b)
    tx = x + 2
    for text, st in t["parts"]:
        if st.startswith("name:"):
            c = st[5:] or None
            st = sgr(ink(c), bold=True)
        room = x + w - 2 - tx
        if room <= 0:
            break
        tx = cv.put(tx, y + 1, cut(text, room), st)
    ui.hit(x, y, w, 3, ("toast",), layer=9)
    return t


# ---------------------------------------------------------------- prototype menu and bar
MENU = [
    ("Scenes", None),
    ("1", "A session needs attention", "attention"),
    ("2", "laptop's link is lost / comes back", "link"),
    ("3", "A session ends", "ends"),
    ("4", "The selected session is deleted elsewhere", "deleted"),
    ("5", "Annotations change on another monitor (api)", "annotated"),
    ("6", "A new session appears", "new"),
    ("7", "Another monitor takes control of the selected session", "elsewhere"),
    ("8", "Five events at once (overflow toast)", "overflow"),
    ("9", "The next annotations save fails", "savefail"),
    ("0", "yak no longer remembers this home (Pair again) / back", "pairagain"),
    ("s", "The pairing store cannot be read", "store"),
    ("Start session (#2594)", None),
    ("d", "Next variant: A form, B command first, C fields and a side list", "sv"),
    ("e", "Changing Machine: each keeps its directory / typed one stays", "srule"),
    ("u", "Recent commands: readable, unreadable, turned off", "srec"),
    ("o", "Launches take 8 s / 1 s", "sslow"),
    ("x", "No sessions", "snone"),
    ("Look", None),
    ("l", "History label (#1304): A web banner, B frame tab, C end rule, D band only", "hist"),
    ("w", "Narrow host (#1306): A squeeze the session, B collapse under 40 left, C under 60 left", "narrow"),
    ("r", "Short host (#1306): A three-line rows scroll, B one-line rows, C collapse", "short"),
    ("c", "Chrome on / off", "chrome"),
    ("t", "Pretend the host gave no colour reply", "notint"),
    ("h", "Highlight: brightened / reversed", "hl"),
    ("n", "Names in their colour / plain", "namecol"),
    ("k", "Key hints on / off", "hints"),
    ("m", "The selected session's program takes the mouse / does not", "takesmouse"),
    ("a", "The selected session is on the alternate screen / normal screen", "altscreen"),
    ("z", "Pretend host size: full, 100x24, 80x24, 60x14, 100x12, 40x10, 30x6, 20x4, 12x3", "size"),
    ("v", "Compare the old row variants A to D", "old"),
    ("b", "Hide / show the prototype bar", "bar"),
    ("q", "Quit the prototype", "quit"),
]


def menu(ui, W, H):
    cv = ui.cv
    lines = []
    for item in MENU:
        if item[1] is None:
            lines.append((item[0], None))
        else:
            lines.append(("%s  %s" % (item[0], item[1]), item))
    w = min(W, max(width(t) for t, _ in lines) + 4)
    h = min(H, len(lines) + 3)
    x, y = (W - w) // 2, max(0, (H - h) // 2)
    st = "97;45"
    cv.fill(x, y, w, h, st)
    cv.put(x + 1, y, cut("PROTOTYPE MENU · F12 or Esc closes", w - 2), st + ";1")
    cv.put(x + 1, y + h - 1, cut(getattr(ui.app, "status_line", ""), w - 2), st)
    for k, (t, item) in enumerate(lines[:h - 3]):
        cv.put(x + 2, y + 2 + k, cut(t, w - 3), st + (";1" if item is None else ""))


def proto_bar(ui, W, H, L):
    app = ui.app
    if not app.bar:
        return
    look = "chrome on" if app.chrome else ("chrome off, tint" if ui.tint else "chrome off, no tint")
    hl = "brightened" if ui.bright else "reversed"
    where = "keys: " + ("drawer" if app.focus == "drawer" else "session")
    m = app.modal()
    if m:
        where = "keys: " + {"ann": "annotations", "large": "sessions list", "palette": "palette",
                            "keys": "key bindings", "links": "links", "start": "start session", "confirm": "confirmation"}[m]
    pend = " · prefix…" if app.prefix_pending else (" · next key → session" if app.send_next else "")
    size = " · host %dx%d" % app.fake_size if app.fake_size else ""
    app.status_line = "%s · highlight %s · %s%s%s · history %s · narrow %s · short %s" % (
        look, hl, where, pend, size, app.hist, app.narrow, app.short)
    hist = " · history %s" % app.hist
    hist = " · dialog %s" % app.start_v
    text = " F12 prototype%s%s " % (hist, pend + size)
    ui.cv.put(max(0, W - width(text)), H - 1, text, "1;97;45")


# ---------------------------------------------------------------- the whole screen
def render(app):
    W, H = app.W, app.H
    cv = Canvas(W, H)
    ui = Ui(app, cv)
    fw, fh = app.size()
    sub = Canvas(fw, fh) if app.fake_size else cv
    sui = Ui(app, sub) if app.fake_size else ui
    snap = app.snapshot
    if snap and "pic" in snap and snap["size"] != (fw, fh):
        app.snapshot_off()  # S5: a resize
        snap = None
    if snap and snap.get("pending"):
        capture(app, fw, fh)
    if app.snapshot and not app.exiting:
        draw_snapshot(sui, app)
    else:
        draw(sui, app)
    if app.fake_size:
        for y in range(min(H, fh)):
            for x in range(min(W, fw)):
                cv.cells[y][x] = sub.cells[y][x]
        for y in range(H):
            if y < fh and fw < W:
                cv.put(fw, y, "┊", "95")
        if fh < H:
            cv.put(0, fh, "┈" * min(W, fw + 1), "95")
        ui.hits = sui.hits
    if app.menu:
        menu(ui, W, H)
    proto_bar(ui, W, H, None)
    return cv, ui


# ---------------------------------------------------------------- snapshot mode (#1298)
def capture(app, fw, fh):
    """Freeze the whole screen as it is now: once as it is copied, once with
    the band's cue (T4), which is never copied."""
    pics = []
    for cue in (False, True):
        app._snap_cue = cue
        c = Canvas(fw, fh)
        draw(Ui(app, c), app)
        pics.append([[list(cell) for cell in row] for row in c.cells])
    app._snap_cue = False
    s = app.cur()
    snap = app.snapshot
    snap.pop("pending", None)
    snap.update(pic=pics[0], shown=pics[1], size=(fw, fh), sid=s.sid if s else None,
                kind=s.kind if s else None, state=app.status(s) if s else None,
                band=layout(app)["band"], notice_x=None)
    row = "".join(c[0] or "\0" for c in pics[1][0])
    i = row.find("Snapshot")
    if snap["band"] and i >= 0:
        for word in ("Direct", "Prefixed"):
            j = row.find(word, i)
            if j >= 0:
                snap["notice_x"] = j + len(word) + 2
                break


def draw_snapshot(ui, app):
    """The frozen picture, the selection on it, a notice over it, and the
    palette if open (T5). New toasts wait; the bell still rings (T1)."""
    cv, snap = ui.cv, app.snapshot
    W, H = snap["size"]
    for y in range(min(H, cv.h)):
        for x in range(min(W, cv.w)):
            cv.cells[y][x] = list(snap["shown"][y][x])
    seltext.snap_draw(ui)
    if app.notice:
        text = app.notice[0]
        x = snap["notice_x"]
        if x is not None and x < W - 2:
            cv.fill(x, 0, W - x, 1)
            cv.put(x, 0, cut(text, W - x - 1), sgr("yellow"))
            finish_band(ui, layout(app))
        else:
            line = " " + cut(text, W - 2) + " "
            cv.put(max(0, (W - width(line)) // 2), H - 1, line, sgr("default", bold=True, inverted=True))
    if app.palette:
        if ui.colours is not None and HOST["truecolor"]:
            backdrop(cv, 0.5)
        palette(ui, layout(app))
    for t in app.toasts:
        if not t.get("rang"):
            t["rang"] = True
            if app.bell:
                app.bell_out += 1


def draw(ui, app):
    cv = ui.cv
    L = layout(app)
    W, H = L["W"], L["H"]
    if app.exiting:
        n = len(app.sessions)
        centred(cv, 0, 0, W, H, [("Exiting: waiting for %d session%s" % (n, "" if n == 1 else "s"), "")])
        return
    if L["too_small"]:
        cv.put(0, 0, cut("Terminal too small", W), "")
        return
    if app.old:
        from . import old_variants as O
        st = {"variant": app.old, "chrome": app.chrome, "notint": app.notint, "sel": 0, "hi": 2,
              "focus": True, "width": None, "bar": False}
        oui = O.Ui(O.Canvas(W, H), st, ui.colours)
        O.screen_small(oui, W, H, st)
        cv.cells = oui.cv.cells
        cv.put(0, H - 2, cut(" Old variant %s: %s · Left/Right switch · Esc back " % (app.old, O.VARIANTS[app.old][0]), W),
               "1;97;45")
        return
    s = app.cur()
    colour = frame_colour(s, app)
    if L["band"]:
        band(ui, L)
    if L["frame"]:
        session_frame(ui, L, colour)
    session_body(ui, L)
    seltext.draw(ui, L)  # #1298
    if L["dw"]:
        drawer(ui, L)
    if app.ann:
        annotations(ui, L)
        if app.ann["active"] and app.ann["field"] == 0 and not L.get("compact"):
            ui.keep = (L["dw"] + 2, H - L["ann_h"] + 2, 20, 1)
        else:
            ui.keep = (L["dw"] + 2, H - L["ann_h"], W - L["dw"] - 2, L["ann_h"])
    # owner, 2026-12-18: behind a dialog everything is darkened, as the web
    # view's backdrop (black at 50%, 40% behind a confirmation) darkens it,
    # where the host told its colours and takes 24-bit colour; a dialog over
    # a dialog darkens the first again, as there
    dim = ui.colours is not None and HOST["truecolor"]
    for on, fn, amount in ((app.large, large, 0.5), (app.links, links_dialog, 0.5), (app.keys, keys_screen, 0.5),
                           (app.start, start.draw, 0.5), (app.palette, palette, 0.5), (app.confirm, confirmation, 0.4)):
        if on:
            if dim:
                backdrop(cv, amount)
            fn(ui, L)
    if app.focus == "drawer" and L["dw"] and not app.modal() and L["frame"]:
        cue = " Keys go to the sessions drawer · Esc returns to the session "
        cue = " " + cut(cue.strip(), W - L["dw"] - 6) + " "
        cx = L["dw"] + (W - L["dw"] - width(cue)) // 2
        cv.put(cx, L["fbottom"], cue, sgr(colour, inverted=True))
    elif app.focus == "drawer" and L["dw"] and not app.modal():
        sx, sy, sw, sh = L["session"]
        cue = " " + cut("Keys go to the sessions drawer · Esc returns to the session", sw - 4) + " "
        cv.put(sx + (sw - width(cue)) // 2, sy + sh - 1, cue, sgr("default", bold=True, inverted=True))
    t = toasts(ui, L)
    if t and not t.get("rang"):
        t["rang"] = True
        if app.bell:
            app.bell_out += 1
