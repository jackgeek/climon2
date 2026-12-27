"""PROTOTYPE, throwaway (#2594): the Start session dialog in the terminal.
Three variants, F12 then d switches: A a form, B the command first, C the
fields with a side list. The rules are those of web-view-look/start.js."""
from . import app as A
from . import data
from .term import BOLD, ITALIC, MUTED, REV, cut, scrollbar, sgr, width

NAMES = {"A": "A form", "B": "Command first", "C": "Fields and a side list"}
OWN = {"local": "~/dev/climon2", "laptop": "/Users/me", "yak": "C:\\Users\\me", "buildbox": "/srv/build"}
DIRS = {"local": ["~/dev/climon2.worktrees/2594", "/var/log", "~/dev/shop", "~"],
        "laptop": ["~/dev/shop/web", "~/dev/shop/api"], "yak": ["C:\\Users\\me\\src\\climon2"], "buildbox": ["~/src/vt"]}
RECENT = {"local": ["cargo test --workspace", "claude", "vim notes.txt", "tail -f /var/log/server.log",
                    "bash -c 'cargo build && ./deploy.sh staging'", "btop", "git log --oneline --graph",
                    "python3 -m http.server 8139", "npm run dev"],
          "laptop": ["npm run dev", "claude --continue", "psql shop_dev", "vim notes.txt"],
          "yak": ["pwsh", "cargo test --workspace", 'cmd /c "dir /s | more"'], "buildbox": ["make all"]}
FIELDS = ["machine", "dir", "cmd", "name", "colour", "det", "cancel", "go"]
LABEL = {"machine": "Machine", "dir": "Working directory", "cmd": "Command", "name": "Name", "colour": "Colour"}


def setup(app):
    app.start, app.start_v, app.start_rule = None, "A", "each"
    app.recents, app.recents_state = {k: list(v) for k, v in RECENT.items()}, "ok"
    app.start_slow = False


def up(app, m):
    return m == "local" or (m in app.relays and app.relays[m].state == "Linked")


def open_(app):
    app.palette = None
    app.start = dict(machine="local", dir=OWN["local"], src="given", kept={}, cmd="", name="", colour=None, det=True,
                     focus="cmd", cur=0, open=None, hi=-1, filt=None, busy=False, err=None, scroll=0)


def offers(app, f):
    D = app.start
    if f == "machine":
        alls = ["local"] + [r.name for r in app.relays.values() if r.state == "Linked"]
    elif f == "dir":
        alls = [OWN[D["machine"]]] + DIRS[D["machine"]]
    elif f == "cmd" and app.recents_state == "ok":
        alls = app.recents[D["machine"]]
    else:
        alls = []
    q = D[f].strip() if D["filt"] == f else ""
    if not q:
        return [(t, []) for t in alls]
    out = []
    for n, t in enumerate(alls):
        at = t.lower().find(q.lower())
        ix = list(range(at, at + len(q))) if at >= 0 else A.subseq_match(q, t)
        if ix:
            out.append((ix[-1] - ix[0] - len(ix), n, t, ix))
    return [(t, ix) for _, _, t, ix in sorted(out)]


def clearable(app, f):
    return f == "cmd" and app.recents_state == "ok" and app.start["filt"] != "cmd" and bool(app.recents[app.start["machine"]])


def empty(app, f):
    m = app.start["machine"]
    if f == "cmd" and app.recents_state == "unreadable":
        return "Recent commands on %s could not be read: permission denied" % m
    if f == "cmd" and app.recents_state == "off":
        return "Recent commands are turned off on %s" % m
    if f == "cmd" and not app.recents[m]:
        return "No recent commands on %s" % m
    return "No match. What you typed is used as it is."


def goto(app, f):
    D = app.start
    D["focus"], D["open"], D["hi"], D["scroll"] = f, None, -1, 0
    if f in ("dir", "cmd", "name"):
        D["cur"] = len(D[f])


def choose(app, f, i):
    D, it = app.start, offers(app, f)
    if f == "cmd" and i == len(it):
        n = len(app.recents[D["machine"]])
        app.confirm = dict(kind="clear", title="Clear recent commands?", buttons=["Cancel", "Clear"], focus=0,
                           body=["Removes all %d recent commands kept on %s, for every monitor." % (n, D["machine"])])
        return
    if i >= len(it):
        return
    t = it[i][0]
    if f == "machine":
        if t != D["machine"]:
            D["kept"][D["machine"]] = (D["dir"], D["src"])
            if app.start_rule == "each":
                D["dir"], D["src"] = D["kept"].get(t, (OWN[t], "given"))
            elif D["src"] != "typed":
                D["dir"], D["src"] = OWN[t], "given"
            D["machine"] = t
    else:
        D[f] = t
        if f == "dir":
            D["src"] = "picked"
    D["filt"] = D["err"] = None
    goto(app, f)


def remove(app, i):
    D, it = app.start, offers(app, "cmd")
    if i < len(it):
        app.recents[D["machine"]].remove(it[i][0])
        n = len(offers(app, "cmd"))
        D["hi"] = min(D["hi"], n - 1)


def shell_sign(t):
    q = ""
    for c in t:
        if q:
            q = "" if c == q else q
        elif c in "'\"":
            q = c
        elif c in "|&;<>()$*?`":
            return c
    return "quote" if q else ""


def launch(app):
    D = app.start
    if D["busy"] or not up(app, D["machine"]):
        return
    m, d, c = D["machine"], D["dir"], D["cmd"].strip()

    def refuse(f, t):
        D["busy"] = False
        goto(app, f)
        D["err"] = t
    D["err"], D["open"], D["hi"] = None, None, -1
    bad = shell_sign(c)
    if not d.strip():
        return refuse("dir", "Enter a working directory.")
    if not (d[0] == "/" or d == "~" or d[:2] in ("~/", "~\\") or d[1:3] == ":\\"):
        return refuse("dir", "Enter a full path, or one that starts with ~/.")
    if bad:
        return refuse("cmd", "A quote is not closed." if bad == "quote" else "%s needs a shell. Quote it, or run %s" % (
            bad, 'cmd /c "…"' if m == "yak" else "bash -c '…'"))
    D["busy"] = True

    def end():
        if app.start is not D or not D["busy"]:
            return
        if not up(app, m):
            D["busy"] = False
        elif "missing" in d:
            refuse("dir", "%s does not exist on %s." % (d, m))
        elif c.startswith("nope"):
            refuse("cmd", "%s was not found on %s (127)." % (c.split()[0], m))
        elif not D["det"] and m == "yak":
            refuse("det", "yak has no desktop to open a window on. No session was started.")
        else:
            app.start = None
            if c and app.recents_state == "ok":
                app.recents[m] = [c] + [x for x in app.recents[m] if x != c]
            s = data.Session(D["name"].strip() or None, c or "bash", "Running", D["colour"], None if m == "local" else m,
                             lines=[data.segs(("(prototype) " + d, data.D)), "$ "])
            app.sessions.insert(0, s)
            app.focus = "session"
            app.switch(s.sid)
            if not D["det"]:
                app.say("A terminal window opened on %s too" % m)
    app.later(8 if app.start_slow else 0.9, end)


def leave(app):
    D, app.start = app.start, None
    if D["busy"]:
        app.say("Stopped waiting. If it starts, the session is in the list")


def key(app, k):
    D = app.start
    f = D["focus"]
    if k == "esc":
        if D["open"]:
            D["open"], D["hi"] = None, -1
            return
        return leave(app)
    if D["busy"]:
        if k in ("enter", " ") and f == "cancel":
            leave(app)
        elif k in ("tab", "btab"):
            D["focus"] = "go" if f == "cancel" else "cancel"
        return
    if k in ("tab", "btab"):
        order = ["cmd", "machine", "dir"] + FIELDS[3:] if app.start_v == "B" else FIELDS
        return goto(app, order[(order.index(f) + (1 if k == "tab" else -1)) % len(order)])
    if f in ("cancel", "go"):
        if k in ("left", "right"):
            return goto(app, "go" if f == "cancel" else "cancel")
        if k in ("enter", " "):
            return leave(app) if f == "cancel" else launch(app)
        return
    if f == "det":
        if k == " ":
            D["det"], D["err"] = not D["det"], None
        elif k == "enter":
            launch(app)
        return
    if f == "colour":
        if k in ("left", "right", "up", "down"):
            row1, row2 = A.PICK_ROW1, A.PICK_ROW2[1:]
            c = D["colour"]
            row = row1 if c in row1 else row2
            i = row.index(c)
            if k in ("left", "right"):
                D["colour"] = row[(i + (1 if k == "right" else -1)) % len(row)]
            elif c is not None:
                D["colour"] = row2[i - 1] if row is row1 else row1[i + 1]
        elif k == "enter":
            launch(app)
        return
    if f != "name" and k in ("down", "up"):
        n = len(offers(app, f)) + clearable(app, f)
        if D["open"] != f:
            D["open"], D["hi"] = f, 0 if n else -1
        elif n:
            D["hi"] += 1 if k == "down" else -1
            D["hi"] = -1 if D["hi"] >= n else n - 1 if D["hi"] < -1 else D["hi"]
        return
    if k == "enter":
        return choose(app, f, D["hi"]) if D["open"] == f and D["hi"] >= 0 else launch(app)
    if f == "machine":
        if k == " ":
            if D["open"]:
                return choose(app, f, max(0, D["hi"]))
            D["open"], D["hi"] = f, 0
        return
    if k == "delete" and f == "cmd" and D["open"] and 0 <= D["hi"] < len(offers(app, f)):
        return remove(app, D["hi"])
    v, c = D[f], D["cur"]
    if k in ("left", "right", "home", "end"):
        D["cur"] = {"left": max(0, c - 1), "right": min(len(v), c + 1), "home": 0, "end": len(v)}[k]
        return
    if k == "backspace":
        v, c = v[:max(0, c - 1)] + v[c:], max(0, c - 1)
    elif k == "delete":
        v = v[:c] + v[c + 1:]
    elif len(k) == 1 and (f != "name" or len(v) < 64):
        v, c = v[:c] + k + v[c:], c + 1
    else:
        return
    D[f], D["cur"], D["err"] = v, c, None
    if f == "dir":
        D["src"] = "typed"
    if f != "name":
        D["filt"], D["open"], D["hi"] = f if v.strip() else None, f, -1


def click(app, act):
    D = app.start
    if D["busy"]:
        if act == ("sbutton", 0):
            leave(app)
        return
    kind = act[0]
    if kind == "sfield":
        was = D["open"] == act[1]
        goto(app, act[1])
        if act[1] == "det":
            D["det"], D["err"] = not D["det"], None
        elif act[2] and not was:
            D["open"] = act[1]
    elif kind == "sitem":
        choose(app, act[1], act[2])
    elif kind == "sremove":
        remove(app, act[1])
    elif kind == "scolour":
        goto(app, "colour")
        D["colour"] = act[1]
    elif kind == "sbutton":
        leave(app) if act[1] == 0 else launch(app)


def draw(ui, L):
    from . import draw as G
    app, cv, D = ui.app, ui.cv, ui.app.start
    W, H, v = L["W"], L["H"], app.start_v
    if v == "C" and W < 84:
        v = "A"  # no room for the side list: a form
    w = min(W, {"A": 72, "B": 76, "C": 104}[v])
    lay = 2
    list_b = max(3, min(7, H - 16)) if v == "B" else 0
    inner = 11 + (list_b + 2 if v == "B" else 0)
    roomy = v != "B" and H >= 22
    if roomy:
        inner += 5
    h = min(H, inner + (2 if ui.chrome else 1))
    x, y = (W - w) // 2, G.centre_y(L, h)
    ix, iy, iw, ih = G.panel(ui, x, y, w, h, "Start session", layer=lay)
    fw = iw if v != "C" else 56
    lx = ix + 19
    down = not up(app, D["machine"])
    at = {}

    def combo(f, yy, fx, wd):
        foc = D["focus"] == f and not D["busy"]
        text = D[f]
        if f == "machine" and down:
            text = "%s: %s" % (D[f], app.relays[D[f]].state)
        arrow = f != "name" and not (v == "B" and f == "cmd") and v != "C"
        if f == "machine":
            G.field(cv, fx, yy, wd, text, None, False, sgr("red") if down else "")
            if foc:
                cv.put(fx, yy, "[", BOLD)
                cv.put(fx + wd - 1, yy, "]", BOLD)
                cv.put(fx + 2, yy, cut(text, wd - 6), BOLD + ";" + ui.hl_fill())
        else:
            G.field(cv, fx, yy, wd - (2 if arrow else 0) if not arrow else wd, text, D["cur"] if foc else None, foc)
            if not text:
                G.placeholder(cv, fx + (3 if foc else 2), yy, "Your shell" if f == "cmd" else "Optional" if f == "name" else "")
        ui.hit(fx, yy, wd, 1, ("sfield", f, f == "machine"), layer=lay)
        if arrow:
            cv.put(fx + wd - 4, yy, " ▾", BOLD if foc else MUTED)
            ui.hit(fx + wd - 4, yy, 4, 1, ("sfield", f, True), layer=lay)
        at[f] = (fx, yy, wd)

    def label(f, yy):
        cv.put(ix, yy, LABEL[f], BOLD if D["focus"] == f else "")

    def items(f, bx, by, bw, n, active):
        it = offers(app, f)
        rows = [("item", t, m) for t, m in it] + ([("clear", "Clear recent commands…", [])] if clearable(app, f) else [])
        if not rows:
            G.placeholder(cv, bx, by, cut(empty(app, f), bw))
            return
        hi = D["hi"] if active else -1
        sc = min(D["scroll"], max(0, len(rows) - n))
        sc = hi if 0 <= hi < sc else hi - n + 1 if hi >= sc + n else sc
        D["scroll"] = sc
        for k, (kind, t, m) in enumerate(rows[sc:sc + n]):
            i, yy = sc + k, by + k
            hl = i == hi
            hx = ui.hl_fill() if hl else ""
            cv.put(bx, yy, " " * bw, hx)
            ui.hit(bx, yy, bw, 1, ("sitem", f, i), layer=lay)
            for j, ch in enumerate(cut(t, bw - (4 if f == "cmd" else 1))):
                st = sgr("yellow", bold=True) if j in m else MUTED if kind == "clear" and not hl else ""
                cv.put(bx + j, yy, ch, ";".join(q for q in (st, hx) if q))
            if hl and f == "cmd" and kind == "item":
                cv.put(bx + bw - 2, yy, "×", BOLD + ";" + hx)
                ui.hit(bx + bw - 3, yy, 3, 1, ("sremove", i), layer=lay)
        if len(rows) > n:
            scrollbar(cv, bx + bw, by, n, len(rows), n, sc)

    yy, step = iy, 2 if roomy else 1
    if v == "B":
        combo("cmd", yy, ix, iw)
        yy += 1
        items("cmd", ix + 2, yy, iw - 4, list_b, D["open"] == "cmd")
        yy += list_b
        G.prule(ui, yy)
        yy += 1
        order = ["machine", "dir", "name"]
    else:
        order = ["machine", "dir", "cmd", "name"]
    if roomy:
        yy += 1
    for f in order:
        label(f, yy)
        combo(f, yy, lx, fw - 19)
        yy += step
    label("colour", yy)
    cv.put(ix, yy + 1, (D["colour"] or "none").replace("-", " "), MUTED)
    foc = D["focus"] == "colour" and not D["busy"]
    for r, row in enumerate((A.PICK_ROW1, A.PICK_ROW2[1:])):
        for k, c in enumerate(row):
            px = lx + 1 + 3 * (k + r)
            cv.put(px, yy + r, "∅ " if c is None else "██", "" if c is None else sgr(c))
            ui.hit(px, yy + r, 2, 1, ("scolour", c), layer=lay)
            if c == D["colour"]:
                cv.put(px - 1, yy + r, "[", BOLD if foc else "")
                cv.put(px + 2, yy + r, "]", BOLD if foc else "")
    yy += 1 + step
    foc = D["focus"] == "det" and not D["busy"]
    hx = BOLD + ";" + ui.hl_fill() if foc else ""
    e = cv.put(lx, yy, "[%s] Detached" % ("x" if D["det"] else " "), hx)
    ui.hit(lx, yy, e - lx, 1, ("sfield", "det", False), layer=lay)
    where = "this machine" if D["machine"] == "local" else D["machine"]
    cv.put(lx, yy + 1, cut("Runs with no window on %s." % where if D["det"] else
                           "Also opens a terminal window on %s's desktop." % where, fw - 19), MUTED)
    yy += 2
    msg = None
    if D["busy"]:
        msg = ("Starting on %s…" % D["machine"], sgr("cyan"))
    elif down:
        r = app.relays[D["machine"]]
        msg = ("%s is not connected: %s." % (r.name, r.reason or "link lost"), sgr("red"))
    elif D["err"]:
        msg = (D["err"], sgr("red"))
    if msg:
        cv.put(ix, iy + ih - 2, cut(msg[0], fw), msg[1])
    bs = [("Stop waiting" if D["busy"] else "Cancel", "", ""), ("Launching…" if D["busy"] else "Launch", "", "" if down or D["busy"] else "pri")]
    G.buttons(ui, ix + fw - G.buttons_width(bs), iy + ih - 1, bs, {"cancel": 0, "go": 1}.get(D["focus"]), "sbutton", lay)
    if v == "C":
        sx = ix + fw + 2
        for k in range(ih):
            cv.put(sx - 1, iy + k, "│", ui.line if ui.chrome else MUTED)
        f = D["focus"] if D["focus"] in ("machine", "dir", "cmd") else None
        cv.put(sx + 1, iy, {"machine": "Machines", "dir": "Directories on " + D["machine"],
                            "cmd": "Recent commands on " + D["machine"]}.get(f, ""), MUTED)
        if f:
            items(f, sx + 1, iy + 2, iw - fw - 4, ih - 3, D["open"] == f)
    G.finish_panel(ui, x, y, w, h)
    f = D["open"]
    if f and v != "C" and not (v == "B" and f == "cmd"):
        fx, fy, wd = at[f]
        n = len(offers(app, f)) + clearable(app, f)
        n = max(1, min(n, 8, max(1, H - fy - 3)))
        cv.fill(fx, fy + 1, wd, n + 2)
        ui.hit(fx, fy + 1, wd, n + 2, ("inside",), lay)
        cv.put(fx, fy + 1, "┌" + "─" * (wd - 2) + "┐", ui.line)
        cv.put(fx, fy + 2 + n, "└" + "─" * (wd - 2) + "┘", ui.line)
        for k in range(n):
            cv.put(fx, fy + 2 + k, "│", ui.line)
            cv.put(fx + wd - 1, fy + 2 + k, "│", ui.line)
        items(f, fx + 2, fy + 2, wd - 4, n, True)
        if ui.tint:
            cv.under(fx, fy + 1, wd, n + 2, ui.strong if not ui.bright else ui.tint)
