"""PROTOTYPE: the monitor's state, its commands and where every key goes.

Pure: no terminal I/O here, so a script can drive it (see check.py)."""
import time

from . import data, seltext
from .keys import show
from .term import width

PREFIX = "ctrl+]"

# (id, name, default keys, group). "prefix x" runs after the prefix; "local x"
# acts only inside its element (the links dialog, the annotations editor).
# owner, 2026-12-18: one default key a command. Direct mode presses it
# alone where a free key exists; Prefixed mode presses the prefix then the
# same key, so the key is the same in both. A command with no free key has
# the prefix then a key in both modes. The one exception: next and
# previous session keep prefix Down and Up too, for macOS, where Alt with
# an arrow arrives only when Option sends Alt (owner, 2026-12-18).
COMMANDS = [
    ("palette", "Command palette", ["ctrl+p"], "Monitor"),
    ("mode.direct", "Direct keys mode", ["prefix 1"], "Monitor"),
    ("mode.prefixed", "Prefixed keys mode", ["prefix 2"], "Monitor"),
    ("session.start", "Start session", ["prefix s"], "Sessions"),  # #2594
    ("sessions.focus", "Open sessions drawer", ["ctrl+s"], "Sessions"),
    ("sessions.large", "Open sessions list", ["ctrl+g"], "Sessions"),
    ("sessions.next", "Next session", ["alt+down", "prefix down"], "Sessions"),
    ("sessions.previous", "Previous session", ["alt+up", "prefix up"], "Sessions"),
    ("attention.jump", "Jump to session needing attention", ["ctrl+f"], "Sessions"),
    ("clipboard.copy", "Copy session clipboard", ["ctrl+y"], "Session"),
    # owner, 2026-12-18 (#1298): the selection's copy, for keys; no default key
    ("selection.copy", "Copy selection", [], "Session"),
    # owner, 2026-12-18 (#1298): freeze the whole screen and select on it
    ("session.snapshot", "Toggle snapshot mode", [], "Session"),
    ("session.take_control", "Take control", ["local t"], "Session"),
    ("session.delete", "Delete session", ["ctrl+k"], "Session"),
    ("session.annotations", "Edit annotations", ["ctrl+e"], "Session"),
    ("session.rename", "Rename session", ["ctrl+r"], "Session"),
    ("session.colour", "Colour session", ["ctrl+u"], "Session"),
    ("session.note", "Edit session note", ["prefix n"], "Session"),
    ("session.revert_field", "Revert field", ["local ctrl+r"], "Session"),
    ("session.send_prefix", "Send prefix to session", ["prefix prefix"], "Session"),
    ("session.send_key", "Send next key to session", [], "Session"),
    ("drawers.toggle", "Hide all drawers", ["ctrl+o"], "Screen"),
    # owner, 2026-12-18: the prefix then Tab moves the keys to the sessions
    # drawer, in the TUI and the web view alike; the web view's two commands
    ("focus.next", "Focus next area", ["prefix tab"], "Screen"),
    ("focus.previous", "Focus previous area", ["prefix btab"], "Screen"),
    ("chrome.toggle", "Toggle chrome", [], "Screen"),
    ("bell.toggle", "Toggle bell", [], "Screen"),
    ("keys.list", "Key bindings", ["ctrl+b"], "Monitor"),
    ("links.open", "Monitor links", ["ctrl+l"], "Links"),
    ("links.pair", "Pair relay", ["local p"], "Links dialog"),
    ("links.edit", "Edit relay", ["local e"], "Links dialog"),
    ("links.disconnect", "Disconnect relay", ["local d"], "Links dialog"),
    ("links.reconnect", "Reconnect relay", ["local r"], "Links dialog"),
    ("links.forget", "Forget relay", ["local delete"], "Links dialog"),
    ("exit", "Exit the monitor", ["prefix x"], "Monitor"),
]
CMD = {c[0]: c for c in COMMANDS}
ORDER = [c[0] for c in COMMANDS]

PICK_ROW1 = [None, "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"]
PICK_ROW2 = [None, "bright-black", "bright-red", "bright-green", "bright-yellow", "bright-blue",
             "bright-magenta", "bright-cyan", "bright-white"]  # index 0 has no bright form


def subseq_match(query, text):
    """The selector's ordered-subsequence matcher, ignoring case: matched indexes or None."""
    q = query.lower()
    t = text.lower()
    idx, j = [], 0
    for i, ch in enumerate(t):
        if j < len(q) and ch == q[j]:
            idx.append(i)
            j += 1
    return idx if j == len(q) else None


def score(idx):
    if not idx:
        return 0
    s = 0
    for a, b in zip(idx, idx[1:]):
        s += 3 if b == a + 1 else 0
    return s - idx[0]


class App:
    def __init__(self, W=117, H=31, now=None):
        self.W, self.H = W, H
        self.clock = now or time.monotonic
        self.sessions = data.make_sessions()
        self.relays = data.make_relays()
        self.sel = self.sessions[0].sid
        # chrome and look
        self.chrome = True
        self.notint = False        # pretend the host gave no colour reply
        self.hl_bright = True      # brightened highlight (24-bit) or reverse
        self.name_colour = True
        self.key_hints = True
        self.mode = "direct"
        self.bell = True
        # drawers
        self.drawer = "small"      # hidden | small | rail (collapsed by ≪, owner 2026-12-18)
        self.collapsed = False     # ≪ pressed: the drawer shows as the rail when open
        self.focus = "session"     # session | drawer
        self.hi = None             # small drawer's highlighted row (sid)
        self.saved_width = None    # #1306: small_width, saved once the user drags or presses + or -
        self.dscroll = 0
        self.hidden_all = False
        self.large = None          # {from, q, cur, hi, scroll}
        # modals
        self.ann = None
        self.palette = None
        self.keys = None
        self.links = None
        self.confirm = None
        self.menu = None           # the prototype menu
        self.old = None            # an old row variant shown for comparison
        self.bar = True            # the prototype bar
        self.hist = "B"            # #1304 (the owner chose B): how read-only history is labelled (draw.HIST)
        self.narrow = "C"          # #1306: the small drawer on a narrow host (draw.NARROW)
        self.short = "B"           # #1306: the small drawer on a short host (draw.SHORT)
        # key routing
        self.prefix_pending = False
        self.send_next = False
        self.bindings = {c[0]: list(c[2]) for c in COMMANDS}
        self.recent = []
        # transient
        self.toasts = []           # queue: dicts {kind, parts, colour, sid, at, rang}
        self.notice = None         # (text, until): the error slot's notice
        # text selected in the session with the mouse: sid, rect, a, b (cells),
        # drag (still held), sig (what the cells showed when it was made)
        self.sel_text = None
        self.last_click = None     # (time, (x, y), count): double and triple clicks
        # snapshot mode (#1298): {"pending"} until the next frame captures
        # it, then {"pic", "shown", "at", "sid", "kind", "state", "band", "notice_x"}
        self.snapshot = None
        self.snap_sel = None
        self._snap_cue = False     # drawing the picture with the band's cue
        self.clip_out = None       # an OSC 52 write for the host, once
        self.timers = []           # (at, fn)
        self.exiting = None
        self.quit = False
        self.save_fails = False    # scene: the next annotations save fails
        self.drag = None
        self.bell_out = 0
        self.proto_note = ""
        self.fake_size = None      # pretend host size (w, h)
        self.copied = {}
        from . import start
        start.setup(self)  # #2594
        self.first_run_toast()

    # ------------------------------------------------------------ basics
    def now(self):
        return self.clock()

    def size(self):
        return self.fake_size or (self.W, self.H)

    def by(self, sid):
        for s in self.sessions:
            if s.sid == sid:
                return s
        return None

    def cur(self):
        return self.by(self.sel)

    def index(self, sid):
        for i, s in enumerate(self.sessions):
            if s.sid == sid:
                return i
        return -1

    def status(self, s):
        return s.shown_status(self.relays)

    def later(self, secs, fn):
        self.timers.append((self.now() + secs, fn))

    def tick(self):
        t = self.now()
        due = [x for x in self.timers if x[0] <= t]
        self.timers = [x for x in self.timers if x[0] > t]
        for _, fn in sorted(due, key=lambda x: x[0]):
            fn()
        if self.notice and self.notice[1] <= t:
            self.notice = None
        snap = self.snapshot
        if snap and "pic" in snap:
            # S5: the session ending or losing its link turns the mode off
            s = self.cur()
            lost = ("Link lost", "Disconnected")
            if (not s or s.sid != snap["sid"] or s.kind != snap["kind"] or s.gone
                    or (self.status(s) in lost and snap["state"] not in lost)):
                self.snapshot_off()
        if not self.snapshot:
            # T1: while frozen, new toasts wait and the shown one keeps its time
            if self.toasts and self.toasts[0].get("shown_at") and t - self.toasts[0]["shown_at"] > 5:
                self.toasts.pop(0)
            if self.toasts and not self.toasts[0].get("shown_at"):
                self.toasts[0]["shown_at"] = t
        self.acknowledge()
        if self.exiting and t >= self.exiting:
            self.quit = True

    def modal(self):
        """The topmost element that takes every key."""
        if self.confirm:
            return "confirm"
        if self.palette:
            return "palette"
        if self.keys:
            return "keys"
        if self.links:
            return "links"
        if self.start:
            return "start"
        if self.large:
            return "large"
        if self.ann and self.ann["active"]:
            return "ann"  # an inactive editor stays open but takes no keys
        return None

    def viewed(self, s):
        return (s and s.sid == self.sel and self.focus == "session" and not self.modal()
                and not self.exiting and not self.snapshot)  # T4: frozen is not viewed

    def acknowledge(self):
        """Pending attention is acknowledged once the session is viewed, ready
        and unobstructed. The prototype waits 2 s of viewing first, so the
        label can be seen."""
        s = self.cur()
        if s and self.status(s) == "Needs attention" and self.viewed(s) and s.kind == "shell" \
                and s.ctl == "here" and not s.acquiring:
            if getattr(self, "_viewing", None) != s.sid:
                self._viewing, self._since = s.sid, self.now()
            elif self.now() - self._since >= 2:
                s.status = "Acknowledged"
        else:
            self._viewing = None

    def target(self):
        """What a session command acts on: the highlighted row while the
        drawer has focus, otherwise the selected session."""
        if getattr(self, "forced", None) is not None:
            return self.by(self.forced)
        if self.palette and self.palette.get("target") is not None:
            return self.by(self.palette["target"])
        if self.focus == "drawer" and self.drawer in ("small", "rail") and self.hi is not None:
            return self.by(self.hi)
        if self.large and self.large.get("hi") is not None:
            return self.by(self.large["hi"])
        return self.cur()

    # ------------------------------------------------------------ toasts
    def toast(self, kind, parts, colour, sid=None):
        if kind == "notice":
            text = "".join(p[0] for p in parts)
            for t in self.toasts:
                if t["kind"] == "notice" and "".join(p[0] for p in t["parts"]) == text:
                    return
        if len([t for t in self.toasts if t["kind"] != "overflow"]) >= 3:
            if not any(t["kind"] == "overflow" for t in self.toasts):
                self.toasts.append(dict(kind="overflow", parts=[("More events occurred. Check sessions list", "")],
                                        colour="bright-black", sid=None, rang=True))
            return
        ring = kind in ("attention", "outcome")
        self.toasts.append(dict(kind=kind, parts=parts, colour=colour, sid=sid, rang=not ring))

    def session_parts(self, s):
        parts = []
        if s.machine:
            parts.append((s.machine + ": ", ""))
        if s.name:
            parts.append((s.name, "name:" + (s.color or "")))
            parts.append((" • " + s.title, ""))
        else:
            parts.append((s.title, ""))
        return parts

    def first_run_toast(self):
        text = "Press %s for commands" % (self.keys_of("palette") or "Ctrl+P")
        self.toast("hint", [(text, "")], "magenta")

    def notify(self, text):
        """A notice: in snapshot mode drawn over the frozen picture."""
        if self.snapshot:
            self.notice = (text, self.now() + 3)
        else:
            self.say(text)

    def say(self, text):
        """A notice in the error slot for 3 seconds, or a toast while every drawer is hidden."""
        if self.hidden_all:
            self.toast("notice", [(text, "")], "bright-black")
        else:
            self.notice = (text, self.now() + 3)

    # ------------------------------------------------------------ keys and bindings
    def spell(self, b):
        """A binding spelled for the current key mode."""
        kind, _, key = b.partition(" ")
        if kind == "prefix":
            k = show(PREFIX) if key == "prefix" else show(key)
            return f"{show(PREFIX)} then {k}"
        if kind == "local":
            return show(key)
        return show(b) if self.mode == "direct" else f"{show(PREFIX)} then {show(b)}"

    def keys_of(self, cid):
        return ", ".join(self.spell(b) for b in self.bindings[cid][:2])

    def command_for(self, key, prefixed):
        for cid in ORDER:
            for b in self.bindings[cid]:
                if prefixed and (b == "prefix " + key or (key == PREFIX and b == "prefix prefix")):
                    return cid
                if not prefixed and b == key:
                    return cid
        return None

    def palette_hint(self):
        return "%s: Commands" % self.keys_of("palette") if self.bindings["palette"] else ""

    # ------------------------------------------------------------ availability
    def unavailable(self, cid):
        m = self.modal()
        W, H = self.size()
        if self.palette and self.palette.get("over") in ("links", "keys"):
            over = self.palette["over"]
            ok = cid in ("exit", "attention.jump", "palette") or (over == "links" and cid.startswith("links."))
            if not ok:
                return "Close the %s first" % ("links dialog" if over == "links" else "key bindings")
            if cid == "palette":
                return "Already open"
        elif self.palette and cid == "palette":
            return "Already open"
        if cid.startswith("links.") and cid != "links.open":
            if m != "links" and not (self.palette and self.palette.get("over") == "links") \
                    and not (m == "palette" and self.links):
                return "Open the links dialog first"
            r = self.relay_hi()
            if cid != "links.pair" and not r:
                return "No relay"
            if cid == "links.disconnect" and r.state in ("Disconnected", "Pair again"):
                return "Not dialled"
            if cid == "links.reconnect" and r.state not in ("Disconnected", "Link lost", "On hold", "Relay full"):
                return "Already linked"
            return ""
        if cid == "session.revert_field":
            return "" if self.ann else "Only in the annotations editor"
        if cid == "session.snapshot":
            return ""
        if cid == "selection.copy" and self.snapshot:
            return ""  # S2: with no selection it copies the whole screen
        if cid == "selection.copy":
            st = self.sel_text
            return "" if st and not st["drag"] and st["sid"] == self.sel else "No text selected"
        if cid == "drawers.toggle":
            if self.large:
                return "Close the sessions list first"
            if self.ann:
                return "Close the annotations editor first"
        t = self.target()
        if cid in ("session.delete", "session.annotations", "session.rename", "session.colour",
                   "session.note", "clipboard.copy", "session.take_control", "session.send_key",
                   "session.send_prefix"):
            if cid in ("session.send_key", "session.send_prefix"):
                t = self.cur()
            if not t:
                return "No session selected"
        if cid in ("session.annotations", "session.rename", "session.colour", "session.note") and H < 5:
            return "Host too small"
        if cid == "session.take_control":
            if not (t.kind == "shell" and t.ctl != "here"):
                return "Not on the placeholder"
        if cid == "clipboard.copy" and not t.clip:
            return "Nothing copied in this session"
        if cid in ("sessions.next", "sessions.previous") and len(self.sessions) < 2:
            return "No other session"
        return ""

    def name_of(self, cid):
        if cid == "bell.toggle":
            return "Toggle bell (%s)" % ("on" if self.bell else "off")
        if cid == "chrome.toggle":
            return "Toggle chrome (%s)" % ("on" if self.chrome else "off")
        return CMD[cid][1]

    # ------------------------------------------------------------ running commands
    def allowed_in_modal(self, cid):
        m = self.modal()
        if not m:
            return True
        if cid in ("exit", "attention.jump"):
            return True
        if m == "ann" and cid in ("session.revert_field", "focus.next", "focus.previous"):
            return True
        if m == "links" and (cid.startswith("links.") or cid == "palette"):
            return True
        if m == "keys" and cid == "palette":
            return True
        if m == "palette" and self.palette.get("over") == "links" and cid.startswith("links."):
            return True
        return False

    def run(self, cid, from_palette=False):
        if not from_palette and not self.allowed_in_modal(cid):
            return  # used up, never reaches the session
        why = self.unavailable(cid)
        if why:
            if not from_palette:
                self.say(why)
            return
        if cid in self.recent:
            self.recent.remove(cid)
        self.recent.insert(0, cid)
        self.snapshot_gate(cid)
        getattr(self, "cmd_" + cid.replace(".", "_"))()

    def cmd_session_start(self):
        from . import start
        self.large = None
        start.open_(self)

    def cmd_palette(self):
        over = self.modal()
        if over not in (None, "links", "keys"):
            return
        t = self.target()
        self.palette = dict(q="", cur=0, hi=0, scroll=0, target=t.sid if t else None, over=over)

    def cmd_mode_direct(self):
        self.mode = "direct"

    def cmd_mode_prefixed(self):
        self.mode = "prefixed"

    def unhide(self):
        if self.hidden_all:
            self.hidden_all = False

    def cmd_sessions_focus(self):
        self.unhide()
        if self.drawer == "hidden":
            self.drawer = "rail" if self.collapsed else "small"  # comes back as it was
            self.focus_drawer()
        elif self.focus != "drawer":
            self.focus_drawer()
        else:
            self.drawer = "hidden"
            self.focus = "session"

    def area(self):
        if self.ann and self.ann["active"]:
            return "ann"
        if self.focus == "drawer" and self.drawer in ("small", "rail") and not self.hidden_all:
            return "drawer"
        return "session"

    def cmd_focus_next(self, step=1):
        """The areas in order: the session, the sessions drawer, the
        annotations editor while it is open. From the session the next is
        always the drawer, opened if it is closed or hidden, at the
        selected session (owner, 2026-12-18)."""
        areas = ["session", "drawer"] + (["ann"] if self.ann else [])
        to = areas[(areas.index(self.area()) + step) % len(areas)]
        if self.area() == "ann" and not self.ann_leave():
            return
        if to == "ann":
            self.focus = "session"
            self.ann_enter()
        elif to == "drawer":
            self.unhide()
            if self.drawer == "hidden":
                self.drawer = "rail" if self.collapsed else "small"  # comes back as it was
            self.focus_drawer()
        else:
            self.focus = "session"

    def cmd_focus_previous(self):
        self.cmd_focus_next(-1)

    def focus_drawer(self):
        self.focus = "drawer"
        s = self.cur()
        self.hi = s.sid if s else (self.sessions[0].sid if self.sessions else None)
        self.keep_visible()

    def cmd_sessions_large(self):
        self.unhide()
        if self.large:
            return
        s = self.cur()
        self.large = dict(frm=self.drawer, focus_was=self.focus, q="", cur=0,
                          hi=s.sid if s else (self.sessions[0].sid if self.sessions else None),
                          scroll=0, fresh=True)

    def cmd_sessions_next(self, step=1):
        if not self.sessions:
            return
        i = self.index(self.sel)
        j = max(0, min(len(self.sessions) - 1, i + step))
        if j != i:
            self.switch(self.sessions[j].sid)

    def cmd_sessions_previous(self):
        self.cmd_sessions_next(-1)

    def cmd_attention_jump(self):
        need = [s for s in self.sessions if self.status(s) == "Needs attention" and s.kind == "shell"
                and not s.pending]
        if not need:
            self.say("No sessions need attention")
            return
        target = max(need, key=lambda s: (s.attention_at, -s.sid))
        # close modal elements first, saving an open annotations field
        if self.ann:
            self.ann_close(save=True, force=True)
        self.confirm = None
        self.palette = None
        self.keys = None
        self.links = None
        if self.large:
            self.large_close()
        if self.focus == "drawer":
            self.focus = "session"
        self.toasts = [t for t in self.toasts if t.get("sid") != target.sid]
        self.switch(target.sid)

    def cmd_clipboard_copy(self):
        t = self.target()
        self.toast("copy", [("Sent to your terminal's clipboard: %d bytes from " % t.clip, "")] +
                   self.session_parts(t), "cyan", t.sid)

    def cmd_selection_copy(self):
        if self.snapshot:
            seltext.snap_copy(self)
        else:
            seltext.copy(self)

    def cmd_session_snapshot(self):
        if self.snapshot:
            return self.snapshot_off()
        self.sel_text = None
        self.snap_sel = None
        self.snapshot = {"pending": True, "at": self.now()}
        if self.hidden_all:
            # T4: no band to carry the cue; the picture is captured without it
            self.notice = ("Snapshot: select and right-click to copy, type to return", self.now() + 3)

    def snapshot_off(self):
        snap = self.snapshot
        if not snap:
            return
        self.snapshot = None
        self.snap_sel = None
        if self.toasts and self.toasts[0].get("shown_at"):
            self.toasts[0]["shown_at"] += self.now() - snap["at"]  # the frozen toast's time resumes

    def snapshot_gate(self, cid):
        """T5: any command but these turns the mode off first."""
        if self.snapshot and cid not in ("palette", "selection.copy", "session.snapshot"):
            self.snapshot_off()

    def cmd_session_take_control(self):
        t = self.target()
        self.acquire(t)

    def cmd_session_delete(self):
        t = self.target()
        final = t.kind == "final" or t.gone
        st = self.status(t)
        self.confirm = dict(kind="delete", sid=t.sid,
                            title="Delete %s?" % t.label(machine=True),
                            body=["It is %s." % st,
                                  "Remove takes it off the list." if final else
                                  "Terminate and remove ends its program, then takes it off the list."],
                            buttons=["Cancel", "Remove" if final else "Terminate and remove"], focus=0,
                            back_focus=self.focus)

    def cmd_session_annotations(self, field=0):
        self.unhide()
        t = self.target()
        if self.large:
            self.large_close()
        if self.ann and not self.ann["active"] and self.ann["sid"] == t.sid:
            self.ann_enter()
            if self.ann_save():
                self.ann_focus(field)
            self.focus = "session"
            return
        self.ann_open(t, field)

    def cmd_session_rename(self):
        self.cmd_session_annotations(0)

    def cmd_session_colour(self):
        self.cmd_session_annotations(1)

    def cmd_session_note(self):
        self.cmd_session_annotations(2)

    def cmd_session_revert_field(self):
        a = self.ann
        f = a["field"]
        if f == 0:
            a["name"] = a["at_focus"]
            a["name_cur"] = len(a["name"])
        elif f == 1:
            a["colour"] = a["at_focus"]
        else:
            a["note"] = a["at_focus"]
            a["note_cur"] = len(a["note"])
        a["msg"] = ""

    def cmd_session_send_prefix(self):
        self.to_session("ctrl+]")

    def cmd_session_send_key(self):
        self.send_next = True

    def cmd_drawers_toggle(self):
        self.hidden_all = not self.hidden_all
        if self.hidden_all:
            self.focus = "session"

    def cmd_chrome_toggle(self):
        self.chrome = not self.chrome
        if self.hidden_all:
            self.toast("notice", [("Chrome on" if self.chrome else "Chrome off", "")], "bright-black")

    def cmd_bell_toggle(self):
        self.bell = not self.bell
        self.toast("notice", [("Bell on" if self.bell else "Bell off", "")], "bright-black")

    def cmd_keys_list(self):
        if self.modal():
            return
        self.keys = dict(hi=0, scroll=0, capture=False, msg="", q="", cur=0, btn=None)

    LINKS_FIRST = "Open the links dialog first"

    def opens_links(self, cid):
        """A relay command chosen in the palette while the links dialog is
        closed: choosing it opens the dialog (owner, 2026-12-18)."""
        return self.unavailable(cid) == self.LINKS_FIRST

    def via_links(self, cid):
        """Open the links dialog for a relay command: Pair goes on to its
        form; the others need a relay chosen, so the focus waits on that
        command's button while Up and Down choose one."""
        self.palette = None
        self.cmd_links_open()
        if not self.links:
            return
        if cid == "links.pair" and not self.unavailable(cid):
            self.cmd_links_pair()
            return
        ids = [b[0] for b in self.links_buttons()]
        self.links["btn"] = ids.index(cid) if cid in ids else None

    def cmd_links_open(self):
        if self.modal():
            return
        self.links = dict(hi=0, scroll=0, form=None, msg="")

    def relay_list(self):
        return list(self.relays.values())

    def relay_hi(self):
        if not self.links:
            return None
        rs = self.relay_list()
        if not rs:
            return None
        return rs[max(0, min(len(rs) - 1, self.links["hi"]))]

    def cmd_links_pair(self):
        r = self.relay_hi()
        again = r is not None and r.state == "Pair again"
        self.palette = None
        self.links["form"] = dict(kind="pair", again=again, relay=r.name if again else None,
                                  fields=[["Address", r.addr if again else ""], ["PIN", ""]],
                                  focus=1 if again else 0, cur=[len(r.addr) if again else 0, 0], msg="", busy=False)

    def cmd_links_edit(self):
        r = self.relay_hi()
        self.palette = None
        self.links["form"] = dict(kind="edit", relay=r.name, fields=[["Name", r.name], ["Address", r.addr]],
                                  orig=[r.name, r.addr], focus=0, cur=[len(r.name), len(r.addr)], msg="", busy=False)

    def cmd_links_disconnect(self):
        r = self.relay_hi()
        r.state = "Disconnected"
        r.reason, r.next = "disconnected here", "Reconnect dials it again"

    def cmd_links_reconnect(self):
        r = self.relay_hi()
        r.state = "Dialling"
        r.reason, r.next = "", ""

        def up():
            if r.state == "Dialling":
                r.state = "Linked"
                r.last = "2026-12-17"
                r.version = r.version if r.version != "-" else "0.9.1"
        self.later(1.2, up)

    def cmd_links_forget(self):
        r = self.relay_hi()
        self.palette = None
        self.confirm = dict(kind="forget", relay=r.name, title="Forget %s?" % r.name,
                            body=["Its link closes now if one is up, and its sessions leave the list.",
                                  "Linking with it again needs a new PIN."],
                            buttons=["Cancel", "Forget"], focus=0)

    def cmd_exit(self):
        if self.ann:
            self.ann_close(save=True, force=True)
        self.exiting = self.now() + 1.2

    # ------------------------------------------------------------ switching and control
    def switch(self, sid):
        """The selector's Enter rules."""
        s = self.by(sid)
        if not s:
            return
        if sid != self.sel:
            self.snapshot_off()  # S5
        self.sel = sid
        self.prefix_pending = False
        a = self.ann
        if a and not a["active"] and a["sid"] != sid:
            # the web view's drawer follows the selected session
            self.ann_open(s, a["field"])
            self.ann["active"] = False
        if s.kind == "shell" and not s.pending and not s.gone:
            if s.ctl != "here" or s.viewed_elsewhere:
                self.acquire(s)
        self.keep_visible()

    def acquire(self, s):
        s.ctl = "here"
        s.viewed_elsewhere = False
        s.acquiring = 2  # Acquiring, then Restoring

        def step():
            s.acquiring -= 1
            if s.acquiring > 0:
                self.later(0.35, step)
        self.later(0.35, step)

    def control_text(self, s):
        if not s:
            return ""
        if self._snap_cue:
            return "Snapshot"  # T4: the band's cue while frozen
        if s.kind in ("final", "down", "waiting") or s.gone:
            return ""
        if s.kind == "toolarge":
            return "Not controlling"
        if s.ctl != "here":
            return "Not controlling"
        if s.acquiring == 2:
            return "Acquiring"
        if s.acquiring == 1:
            return "Restoring"
        if s.scroll:
            return "History"
        return "Controlling"

    # ------------------------------------------------------------ the small drawer
    def pitch(self):
        """Lines a session takes in the drawer: three and a rule, or a
        block and a gap while collapsed."""
        return 4 if self.shown_drawer() in ("small", None) else 2

    @property
    def dwidth(self):
        """#1306 (owner, 2026-12-18): the default is 15% of the host, at
        least 30 cells; the user may then make it narrower or wider by
        dragging or with + and -, and that width is saved in cells."""
        if self.saved_width is not None:
            return self.saved_width
        return max(self.size()[0] * 15 // 100, 30)

    @dwidth.setter
    def dwidth(self, v):
        self.saved_width = v

    def shown_drawer(self):
        """#1306: the form the sessions drawer is drawn in on this host:
        None, "small" (three-line rows), "line" (one-line rows) or "rail"
        (collapsed). The saved state and width never change: the host's
        size only picks how they are shown."""
        if self.hidden_all or self.drawer not in ("small", "rail"):
            return None
        W, H = self.size()
        rail = "rail" if W >= 15 else None  # RAIL_W + 10: no rail under 15 columns
        if self.drawer == "rail":
            return rail
        need = {"A": 10, "B": 40, "C": 60}[self.narrow]
        if self.narrow != "A" and W - max(12, self.dwidth) < need:
            return rail
        if H - 2 < 12:  # under the band and its rule, room for fewer than three three-line rows
            if self.short == "B":
                return "line"
            if self.short == "C":
                return rail
        return "small"

    def keep_visible(self):
        target = self.hi if self.focus == "drawer" and self.hi is not None else self.sel
        i = self.index(target)
        if i < 0:
            return
        W, H = self.size()
        ih = H - 2
        p = self.pitch()
        t0, t1 = i * p, i * p + p - 1
        if t0 < self.dscroll:
            self.dscroll = t0
        if t1 > self.dscroll + ih:
            self.dscroll = t1 - ih
        self.dscroll = max(0, self.dscroll)

    def drawer_key(self, k):
        rows = self.sessions
        if not rows:
            if k == "esc":
                self.focus = "session"
            return
        i = self.index(self.hi) if self.hi is not None else -1
        W, H = self.size()
        page = max(1, (H - 2) // self.pitch())
        move = {"up": -1, "down": 1, "pgup": -page, "pgdn": page}
        if k in move:
            j = 0 if i < 0 else max(0, min(len(rows) - 1, i + move[k]))
            self.hi = rows[j].sid
            self.keep_visible()
        elif k == "home":
            self.hi = rows[0].sid
            self.keep_visible()
        elif k == "end":
            self.hi = rows[-1].sid
            self.keep_visible()
        elif k == "enter":
            if self.hi is not None and self.by(self.hi):
                self.focus = "session"
                self.switch(self.hi)
        elif k == "esc":
            self.focus = "session"
        elif k == "/":
            self.cmd_sessions_large()
        elif k in ("+", "=") and self.shown_drawer() in ("small", "line"):
            self.dwidth = min(W - 10, self.dwidth + 1)
        elif k == "-" and self.shown_drawer() in ("small", "line"):
            self.dwidth = max(12, self.dwidth - 1)
        elif k == "delete":
            self.run("session.delete", from_palette=True)
        # typed characters, Tab, Backspace, Left and Right: ignored, never sent

    # ------------------------------------------------------------ the large drawer
    def search_text(self, s):
        st = self.status(s)
        lab = s.label()
        return f"{st} {s.machine}: {lab}" if s.machine else f"{st} {lab}"

    def large_rows(self):
        q = self.large["q"]
        if not q:
            return list(self.sessions)
        return [s for s in self.sessions if subseq_match(q, self.search_text(s)) is not None]

    def large_close(self):
        if not self.large:
            return
        frm = self.large["frm"]
        self.drawer = frm
        self.focus = self.large["focus_was"] if frm in ("small", "rail") else "session"
        self.large = None

    def large_key(self, k):
        L = self.large
        rows = self.large_rows()
        ids = [s.sid for s in rows]
        i = ids.index(L["hi"]) if L["hi"] in ids else -1
        W, H = self.size()
        page = max(1, H - 6)
        move = {"up": -1, "down": 1, "pgup": -page, "pgdn": page}
        if k in move:
            if rows:
                j = 0 if i < 0 else max(0, min(len(rows) - 1, i + move[k]))
                L["hi"] = rows[j].sid
                L["fresh"] = False
        elif k == "enter":
            if i >= 0:
                sid = L["hi"]
                self.large_close()
                if self.focus == "drawer":
                    self.focus = "session"
                self.switch(sid)
        elif k == "esc":
            self.large_close()
        elif k == "delete":
            if i >= 0:
                self.run("session.delete", from_palette=True)
        elif k == "home":
            L["cur"] = 0
        elif k == "end":
            L["cur"] = len(L["q"])
        elif k == "left":
            L["cur"] = max(0, L["cur"] - 1)
        elif k == "right":
            L["cur"] = min(len(L["q"]), L["cur"] + 1)
        elif k == "backspace":
            if L["cur"] > 0:
                L["q"] = L["q"][:L["cur"] - 1] + L["q"][L["cur"]:]
                L["cur"] -= 1
                self.large_requery()
        elif len(k) == 1:
            self.large_type(k)

    def large_type(self, text):
        L = self.large
        L["q"] = L["q"][:L["cur"]] + text + L["q"][L["cur"]:]
        L["cur"] += len(text)
        self.large_requery()

    def large_requery(self):
        rows = self.large_rows()
        self.large["hi"] = rows[0].sid if rows else None
        self.large["scroll"] = 0

    # ------------------------------------------------------------ the palette
    def palette_entries(self):
        q = self.palette["q"]
        out = []
        for n, cid in enumerate(ORDER):
            name = self.name_of(cid)
            idx = subseq_match(q, name) if q else []
            if idx is None:
                continue
            out.append((cid, name, idx, n))
        if q:
            out.sort(key=lambda e: (-score(e[2]), e[3]))
        else:
            rec = [e for c in self.recent for e in out if e[0] == c]
            out = rec + [e for e in out if e[0] not in self.recent]
        return out

    def dismiss(self, m):
        """Close the topmost dialog as Escape does, unless it holds a form."""
        if m == "confirm":
            self.confirm_key("esc")
        elif m == "palette":
            self.palette_key("esc")
        elif m == "keys" and not self.keys["capture"]:
            self.keys_key("esc")
        elif m == "links" and not self.links["form"]:
            self.links_key("esc")
        elif m == "large":
            self.large_key("esc")

    def wheel(self, step):
        """owner, 2026-12-18: the wheel over a dialog's list moves the
        highlight one row a notch, as the web view's lists do; the list
        scrolls only to keep the highlighted row in sight."""
        k = "down" if step > 0 else "up"
        m = self.modal()
        if m == "palette":
            self.palette_key(k)
        elif m == "large":
            self.large_key(k)
        elif m == "keys" and not self.keys["capture"]:
            self.keys_key(k)
        elif m == "links" and not self.links["form"]:
            self.links_key(k)

    def palette_key(self, k):
        P = self.palette
        ents = self.palette_entries()
        move = {"up": -1, "down": 1, "pgup": -12, "pgdn": 12}
        if k in move:
            P["hi"] = max(0, min(len(ents) - 1, P["hi"] + move[k]))
        elif k == "enter":
            if ents:
                cid = ents[P["hi"]][0]
                if self.opens_links(cid):
                    return self.via_links(cid)
                if self.unavailable(cid):
                    return
                target = P["target"]
                self.palette = None
                self.run_from_palette(cid, target)
        elif k == "esc":
            self.palette = None
        elif k == "home":
            P["cur"] = 0
        elif k == "end":
            P["cur"] = len(P["q"])
        elif k == "left":
            P["cur"] = max(0, P["cur"] - 1)
        elif k == "right":
            P["cur"] = min(len(P["q"]), P["cur"] + 1)
        elif k == "backspace":
            if P["cur"] > 0:
                P["q"] = P["q"][:P["cur"] - 1] + P["q"][P["cur"]:]
                P["cur"] -= 1
                P["hi"] = 0
        elif len(k) == 1:
            self.palette_type(k)

    def palette_type(self, text):
        P = self.palette
        P["q"] = P["q"][:P["cur"]] + text + P["q"][P["cur"]:]
        P["cur"] += len(text)
        P["hi"] = 0

    def run_from_palette(self, cid, target):
        self.forced = target
        try:
            if self.unavailable(cid) or not self.allowed_in_modal(cid):
                return
            if cid in self.recent:
                self.recent.remove(cid)
            self.recent.insert(0, cid)
            self.snapshot_gate(cid)
            getattr(self, "cmd_" + cid.replace(".", "_"))()
        finally:
            self.forced = None

    # ------------------------------------------------------------ annotations editor
    def ann_open(self, s, field):
        W, H = self.size()
        ro = None
        if not s.annotations:
            ro = "This session's daemon cannot store a name, colour or note."
        elif s.kind == "final" or s.gone:
            ro = "The session has ended"
        elif s.kind in ("down", "waiting") or self.status(s) in ("Link lost", "Disconnected"):
            ro = "Not connected"
        self.ann = dict(sid=s.sid, field=field, name=s.name or "", name_cur=len(s.name or ""),
                        colour=s.color, note=s.note, note_cur=len(s.note), note_scroll=0,
                        msg=ro or "", ro=ro, failed=False, warned=False, at_focus=None, active=True)
        self.ann_focus(field)

    def ann_leave(self):
        """owner, 2026-12-18: the keys leave the editor (a click in the
        session, or the next area) and it stays open, as the web view's
        drawer does. The focused field is saved first, as moving between
        fields saves it; if that fails the keys stay."""
        if not self.ann_save():
            return False
        self.ann["active"] = False
        return True

    def ann_enter(self):
        self.ann["active"] = True
        self.ann["at_focus"] = self.ann_value(self.ann["field"])

    def ann_value(self, f):
        a = self.ann
        return [a["name"], a["colour"], a["note"]][f]

    def ann_focus(self, f):
        self.ann["field"] = f
        self.ann["at_focus"] = self.ann_value(f)

    def ann_save(self):
        """Save the focused field; False if the save failed."""
        a = self.ann
        s = self.by(a["sid"])
        if a["ro"] or not s:
            return True
        f = a["field"]
        stored = [s.name or "", s.color, s.note][f]
        val = self.ann_value(f)
        if val == stored:
            return True
        if self.save_fails:
            self.save_fails = False
            a["failed"] = True
            a["msg"] = "Could not save the %s: the session's daemon refused it" % ["name", "colour", "note"][f]
            return False
        if f == 0:
            s.name = val or None
        elif f == 1:
            s.color = val
        else:
            s.note = val
        a["failed"] = False
        a["warned"] = False
        if a["msg"] == "Changed on another monitor":
            a["msg"] = ""
        return True

    def ann_move(self, step):
        if not self.ann_save():
            return
        self.ann_focus((self.ann["field"] + step) % 3)

    def ann_close(self, save=True, force=False):
        a = self.ann
        if save and not self.ann_save() and not force:
            return
        self.ann = None

    def ann_key(self, k):
        a = self.ann
        f = a["field"]
        if k == "tab":
            return self.ann_move(1)
        if k == "btab":
            return self.ann_move(-1)
        if k == "esc":
            if a["failed"]:
                if a["warned"]:
                    self.ann = None
                    return
                a["warned"] = True
                a["msg"] = "Not saved. Esc again discards it"
                return
            if a["ro"]:
                self.ann = None
                return
            if self.ann_save():
                self.ann = None
            return
        if a["ro"]:
            return
        if a["warned"]:
            a["warned"] = False
        if f == 0:
            self.ann_edit_line(k, "name", "name_cur", 64, "Names are at most 64 characters")
            if k == "enter":
                self.ann_move(1)
        elif f == 1:
            self.ann_pick(k)
            if k == "enter":
                self.ann_move(1)
        else:
            self.ann_edit_note(k)

    def ann_edit_line(self, k, key, curk, limit, msg):
        a = self.ann
        v, c = a[key], a[curk]
        if k == "left":
            c = max(0, c - 1)
        elif k == "right":
            c = min(len(v), c + 1)
        elif k == "home":
            c = 0
        elif k == "end":
            c = len(v)
        elif k == "backspace":
            if c > 0:
                v, c = v[:c - 1] + v[c:], c - 1
        elif k == "delete":
            v = v[:c] + v[c + 1:]
        elif len(k) == 1:
            if len(v) >= limit:
                a["msg"] = msg
                return
            v, c = v[:c] + k + v[c:], c + 1
        a[key], a[curk] = v, c

    def ann_pick(self, k):
        a = self.ann
        c = a["colour"]
        if c in PICK_ROW1:
            row, i = 1, PICK_ROW1.index(c)
        else:
            row, i = 2, PICK_ROW2.index(c)
        if k in ("left", "right"):
            step = -1 if k == "left" else 1
            if row == 1:
                a["colour"] = PICK_ROW1[(i + step) % 9]
            else:
                j = (i - 1 + step) % 8 + 1
                a["colour"] = PICK_ROW2[j]
        elif k == "down" and row == 1 and i > 0:
            a["colour"] = PICK_ROW2[i]
        elif k == "up" and row == 2:
            a["colour"] = PICK_ROW1[i]

    def ann_lines(self):
        """The note's lines and where the cursor is, as (line, col)."""
        a = self.ann
        lines = a["note"].split("\n")
        before = a["note"][:a["note_cur"]].split("\n")
        return lines, (len(before) - 1, len(before[-1]))

    def ann_edit_note(self, k):
        a = self.ann
        v, c = a["note"], a["note_cur"]
        lines, (ln, col) = self.ann_lines()

        def offset(l, cc):
            return sum(len(x) + 1 for x in lines[:l]) + min(cc, len(lines[l]))
        if k == "left":
            c = max(0, c - 1)
        elif k == "right":
            c = min(len(v), c + 1)
        elif k == "up" and ln > 0:
            c = offset(ln - 1, col)
        elif k == "down" and ln < len(lines) - 1:
            c = offset(ln + 1, col)
        elif k == "home":
            c = offset(ln, 0)
        elif k == "end":
            c = offset(ln, len(lines[ln]))
        elif k == "pgup":
            a["note_scroll"] = max(0, a["note_scroll"] - 3)
        elif k == "pgdn":
            a["note_scroll"] += 3
        elif k == "backspace":
            if c > 0:
                v, c = v[:c - 1] + v[c:], c - 1
        elif k == "delete":
            v = v[:c] + v[c + 1:]
        elif k == "enter" or len(k) == 1:
            ch = "\n" if k == "enter" else k
            if len((v + ch).encode()) > 4096:
                a["msg"] = "Notes are at most 4096 bytes"
                return
            v, c = v[:c] + ch + v[c:], c + 1
        a["note"], a["note_cur"] = v, c

    def ann_paste(self, text):
        a = self.ann
        if a["ro"]:
            return
        f = a["field"]
        if f == 0:
            clean = "".join(" " if ch in "\r\n\t" else ch for ch in text if ch >= " " or ch in "\r\n\t")
            if len(a["name"]) + len(clean) > 64:
                a["msg"] = "Names are at most 64 characters"
                return
            c = a["name_cur"]
            a["name"] = a["name"][:c] + clean + a["name"][c:]
            a["name_cur"] += len(clean)
        elif f == 2:
            clean = text.replace("\r\n", "\n").replace("\r", "\n")
            clean = "".join(ch for ch in clean if ch >= " " or ch in "\n\t")
            if len((a["note"] + clean).encode()) > 4096:
                a["msg"] = "Notes are at most 4096 bytes"
                return
            c = a["note_cur"]
            a["note"] = a["note"][:c] + clean + a["note"][c:]
            a["note_cur"] += len(clean)

    # ------------------------------------------------------------ key bindings screen
    def key_rows(self, every=False):
        """(heading or None, cid) in groups, filtered by the search as the
        palette filters (owner, 2026-12-18): a heading shows only over a
        group with a command left under it; within a group the best match
        comes first, as in the palette."""
        q = "" if every or not self.keys else self.keys["q"]
        out = []
        groups = []
        for c in COMMANDS:
            if c[3] not in groups:
                groups.append(c[3])
        for g in groups:
            hits = []
            for n, c in enumerate(COMMANDS):
                if c[3] != g:
                    continue
                idx = subseq_match(q, self.name_of(c[0])) if q else []
                if idx is not None:
                    hits.append((-score(idx) if q else 0, n, c[0]))
            if hits:
                out.append((g, None))
                out += [(None, cid) for _, _, cid in sorted(hits)]
        return out

    def key_match(self, cid):
        q = self.keys["q"] if self.keys else ""
        return subseq_match(q, self.name_of(cid)) or [] if q else []

    def key_sel(self):
        rows = [r for r in self.key_rows() if r[1]]
        if not rows:
            return None
        return rows[max(0, min(len(rows) - 1, self.keys["hi"]))][1]

    KEY_BUTTONS = [("Change", "Enter", ""), ("Remove", "Del", ""), ("Reset", "", ""),
                   ("Reset all", "", "danger"), ("Close", "Esc", "")]

    def press_keys_button(self, i):
        K = self.keys
        cid = self.key_sel()
        word = self.KEY_BUTTONS[i][0]
        if word == "Close":
            self.keys = None
        elif word == "Reset all":
            def reset():
                self.bindings = {c[0]: list(c[2]) for c in COMMANDS}
            self.confirm = dict(kind="resetall", title="Reset every key?",
                                body=["Every command gets its default keys back."],
                                buttons=["Cancel", "Reset all"], focus=0, on_yes=reset)
        elif not cid:
            return
        elif word == "Change":
            K["capture"] = True
            K["msg"] = ""
        elif word == "Remove":
            if self.bindings[cid]:
                self.bindings[cid].pop()
        elif word == "Reset":
            self.bindings[cid] = list(CMD[cid][2])

    def keys_type(self, text):
        K = self.keys
        K["q"] = K["q"][:K["cur"]] + text + K["q"][K["cur"]:]
        K["cur"] += len(text)
        K["hi"] = 0
        K["msg"] = ""

    def keys_key(self, k):
        K = self.keys
        n = len([r for r in self.key_rows() if r[1]])
        if K["capture"]:
            cid = self.key_sel()
            if k == "esc":
                K["capture"] = False
                K["msg"] = ""
                return
            if k == PREFIX:
                K["msg"] = "This is the prefix"
                return
            if k in ("tab", "enter", "backspace"):
                K["msg"] = "Ctrl+%s is %s" % ({"tab": "I", "enter": "M", "backspace": "H"}[k], show(k))
                return
            if k.startswith("f") and k[1:].isdigit() or k in ("insert",):
                K["msg"] = "The monitor cannot bind this key"
                return
            if k.startswith("ctrl+alt+"):
                K["msg"] = "Ctrl+Alt is AltGr on Windows"
                return
            if cid == "session.take_control":
                K["msg"] = "Set client.take_control_key instead"
                return
            local = CMD[cid][3] == "Links dialog"
            b = ("local " + k) if local else (("prefix " + k) if len(k) == 1 else k)
            other = [c for c in ORDER if c != cid and b in self.bindings[c]]
            if other:
                prev = other[0]

                def take():
                    self.bindings[prev].remove(b)
                    self.bindings[cid] = (self.bindings[cid] + [b])[-2:]
                self.confirm = dict(kind="rebind", title="%s is %s's key" % (self.spell(b), CMD[prev][1]),
                                    body=["Give it to %s instead?" % CMD[cid][1]],
                                    buttons=["Cancel", "Give it"], focus=0, on_yes=take)
            else:
                self.bindings[cid] = (self.bindings[cid] + [b])[-2:]
            K["capture"] = False
            K["msg"] = "May not work on macOS unless Option sends Alt" if k.startswith("alt+") and len(k) == 5 else ""
            return
        # owner, 2026-12-18: typing searches, as in the palette; Reset and
        # Reset all are buttons, which Tab reaches
        nb = len(self.KEY_BUTTONS)
        b = K["btn"]
        if k == "tab":
            K["btn"] = 0 if b is None else (b + 1 if b + 1 < nb else None)
            return
        if k == "btab":
            K["btn"] = nb - 1 if b is None else (b - 1 if b > 0 else None)
            return
        if b is not None and k in ("left", "right"):
            K["btn"] = max(0, min(nb - 1, b + (1 if k == "right" else -1)))
            return
        if b is not None and k in ("enter", " "):
            return self.press_keys_button(b)
        move = {"up": -1, "down": 1, "pgup": -10, "pgdn": 10}
        if k in move:
            K["hi"] = max(0, min(n - 1, K["hi"] + move[k]))
            K["msg"] = ""
        elif k == "enter":
            self.press_keys_button(0)
        elif k == "delete":
            self.press_keys_button(1)
        elif k == "esc":
            self.keys = None
        elif k == "left":
            K["cur"] = max(0, K["cur"] - 1)
        elif k == "right":
            K["cur"] = min(len(K["q"]), K["cur"] + 1)
        elif k == "home":
            K["cur"] = 0
        elif k == "end":
            K["cur"] = len(K["q"])
        elif k == "backspace":
            if K["cur"] > 0:
                K["q"] = K["q"][:K["cur"] - 1] + K["q"][K["cur"]:]
                K["cur"] -= 1
                K["hi"] = 0
        elif len(k) == 1:
            if b is not None:
                K["btn"] = None  # typing goes back to the search
            self.keys_type(k)

    def source(self, cid):
        return "default" if self.bindings[cid] == list(CMD[cid][2]) else "saved"

    # ------------------------------------------------------------ links dialog
    def links_buttons(self):
        """The links dialog's buttons, as the web view's: (cid, word, key, kind)."""
        r = self.relay_hi()
        out = []
        for cid, word, kind in (("links.pair", "Pair again" if r and r.state == "Pair again" else "Pair", ""),
                                ("links.edit", "Edit", ""), ("links.disconnect", "Disconnect", ""),
                                ("links.reconnect", "Reconnect", ""), ("links.forget", "Forget", "danger")):
            if not self.unavailable(cid):
                key = self.bindings[cid][0].split(" ", 1)[1] if self.bindings[cid] else ""
                out.append((cid, word, "Del" if key == "delete" else key.upper(), kind))
        out.append(("close", "Close", "Esc", ""))
        return out

    def press_links_button(self, i):
        bs = self.links_buttons()
        if not 0 <= i < len(bs):
            return
        cid = bs[i][0]
        if cid == "close":
            self.links = None
            return
        getattr(self, "cmd_" + cid.replace(".", "_"))()

    def links_key(self, k):
        L = self.links
        if L["form"]:
            return self.form_key(k)
        rs = self.relay_list()
        bs = self.links_buttons()
        b = L.get("btn")
        if b is not None and b >= len(bs):
            b = L["btn"] = len(bs) - 1
        # Tab walks the relays' list, then each button; Space or Enter
        # presses the focused button (owner, 2026-12-18)
        if k == "tab":
            L["btn"] = 0 if b is None else (b + 1 if b + 1 < len(bs) else None)
            return
        if k == "btab":
            L["btn"] = len(bs) - 1 if b is None else (b - 1 if b > 0 else None)
            return
        if b is not None and k in ("left", "right"):
            L["btn"] = max(0, min(len(bs) - 1, b + (1 if k == "right" else -1)))
            return
        if b is not None and k in ("enter", " "):
            return self.press_links_button(b)
        move = {"up": -1, "down": 1, "pgup": -5, "pgdn": 5}
        if k in move or k in ("home", "end"):
            # another relay shows other buttons: the focus stays on the
            # same command, or on Close if that one has gone
            was = bs[b][0] if b is not None else None
            if k in move:
                L["hi"] = max(0, min(len(rs) - 1, L["hi"] + move[k]))
            else:
                L["hi"] = 0 if k == "home" else max(0, len(rs) - 1)
            if was:
                ids = [x[0] for x in self.links_buttons()]
                L["btn"] = ids.index(was) if was in ids else len(ids) - 1
        elif k == "esc":
            self.links = None
        else:
            for cid in ("links.pair", "links.edit", "links.disconnect", "links.reconnect", "links.forget"):
                if "local " + k in self.bindings[cid] or "local " + k.lower() in self.bindings[cid]:
                    if not self.unavailable(cid):
                        getattr(self, "cmd_" + cid.replace(".", "_"))()
                    return

    def form_buttons(self):
        """The form's buttons, as the web view's: (word, kind); the last
        is the form's default, which Enter in a field presses."""
        kind = self.links["form"]["kind"]
        if kind == "name":
            return [("Keep name", "pri")]
        return [("Cancel", ""), ("Pair" if kind == "pair" else "Save", "pri")]

    def press_form_button(self, i):
        bs = self.form_buttons()
        if bs[i][0] == "Cancel":
            self.links["form"] = None
        else:
            self.form_submit()

    def form_key(self, k):
        F = self.links["form"]
        if F["busy"]:
            return  # while a pairing runs, every key is ignored but exit
        n = len(F["fields"])
        nb = len(self.form_buttons())
        if k == "esc":
            if F["kind"] == "name":
                self.links["form"] = None
            else:
                self.links["form"] = None
            return
        # Tab walks the fields, then the buttons (owner, 2026-12-18)
        if k in ("tab", "down"):
            F["focus"] = (F["focus"] + 1) % (n + nb)
            return
        if k in ("btab", "up"):
            F["focus"] = (F["focus"] - 1) % (n + nb)
            return
        if F["focus"] >= n:
            if k in ("enter", " "):
                return self.press_form_button(F["focus"] - n)
            if k in ("left", "right"):
                F["focus"] = n + max(0, min(nb - 1, F["focus"] - n + (1 if k == "right" else -1)))
            return
        if k == "enter":
            return self.form_submit()
        i = F["focus"]
        v, c = F["fields"][i][1], F["cur"][i]
        if k == "left":
            c = max(0, c - 1)
        elif k == "right":
            c = min(len(v), c + 1)
        elif k == "home":
            c = 0
        elif k == "end":
            c = len(v)
        elif k == "backspace":
            if c > 0:
                v, c = v[:c - 1] + v[c:], c - 1
        elif k == "delete":
            v = v[:c] + v[c + 1:]
        elif len(k) == 1:
            v, c = v[:c] + k + v[c:], c + 1
        F["fields"][i][1], F["cur"][i] = v, c
        F["msg"] = ""

    def form_submit(self):
        F = self.links["form"]
        if F["kind"] == "pair":
            addr, pin = F["fields"][0][1].strip(), F["fields"][1][1]
            digits = pin.replace("-", "").replace(" ", "")
            if not addr:
                F["msg"] = "Type the address that reaches the relay"
                return
            if not (len(digits) == 8 and digits.isdigit()):
                F["msg"] = "A PIN is 8 digits"
                return
            F["busy"] = True
            F["msg"] = ""

            def done():
                F["busy"] = False
                if "unreachable" in addr:
                    F["msg"] = "Could not reach %s" % addr
                elif digits == "00000000":
                    F["msg"] = "The relay has no invitation open: press p there to get a PIN"
                elif digits == "11111111":
                    F["msg"] = "The pairing failed: the PIN did not match"
                else:
                    if F["again"]:
                        r = self.relays[F["relay"]]
                        r.state = "Linked"
                        self.links["form"] = None
                        return
                    base = addr.split(":")[0].split(".")[0] or "relay"
                    name, k = base, 2
                    while name in self.relays:
                        name, k = "%s-%d" % (base, k), k + 1
                    self.relays[name] = data.Relay(name, "Linked", "0.9.1", addr, "2026-12-17",
                                                   "a7e1 03bd 4c92 e5f8", "2026-12-17")
                    self.links["hi"] = list(self.relays).index(name)
                    self.links["form"] = dict(kind="name", relay=name, fields=[["Name", name]], focus=0,
                                              cur=[len(name)], msg="", busy=False, fp="a7e1 03bd 4c92 e5f8")
            self.later(1.5, done)
        elif F["kind"] in ("name", "edit"):
            new = F["fields"][0][1].strip()
            old = F["relay"]
            if new != old and new in self.relays:
                F["msg"] = "Another relay is called %s: choose another name" % new
                return
            if not new:
                F["msg"] = "A relay needs a name"
                return
            r = self.relays.pop(old)
            r.name = new
            if F["kind"] == "edit":
                addr = F["fields"][1][1].strip()
                if addr != r.addr:
                    r.addr = addr
                    if r.state not in ("Linked", "Disconnected"):
                        r.state = "Dialling"
            items = list(self.relays.items())
            pos = [n for n, _ in items]
            self.relays = {}
            # keep the dialog's order
            for n, rr in items:
                self.relays[n] = rr
            self.relays[new] = r
            for s in self.sessions:
                if s.machine == old:
                    s.machine = new
            self.links["form"] = None
            self.links["hi"] = list(self.relays).index(new)

    # ------------------------------------------------------------ confirmations
    def confirm_key(self, k):
        C = self.confirm
        if k in ("tab", "right"):
            C["focus"] = (C["focus"] + 1) % len(C["buttons"])
        elif k in ("btab", "left"):
            C["focus"] = (C["focus"] - 1) % len(C["buttons"])
        elif k == "esc":
            self.confirm = None
        elif k in ("enter", " "):
            yes = C["focus"] == 1
            self.confirm = None
            if yes:
                self.confirmed(C)

    def confirmed(self, C):
        if C["kind"] == "clear":  # #2594
            self.recents[self.start["machine"]] = []
            self.start["hi"] = -1
            return
        if C["kind"] == "delete":
            s = self.by(C["sid"])
            if not s:
                return
            if s.kind == "final" or s.gone:
                s.pending = "Removing"
                self.later(0.8, lambda: self.remove(s.sid))
            else:
                s.pending = "Terminating"

                def removing():
                    s.pending = "Removing"
                    s.kind = "final"
                    self.later(0.8, lambda: self.remove(s.sid))
                self.later(1.5, removing)
        elif C["kind"] == "forget":
            r = self.relays.pop(C["relay"], None)
            if r:
                self.sessions = [s for s in self.sessions if s.machine != r.name]
                if not self.by(self.sel):
                    self.sel = self.sessions[0].sid if self.sessions else None
            if self.links:
                self.links["hi"] = max(0, min(self.links["hi"], len(self.relays) - 1))
        elif C.get("on_yes"):
            C["on_yes"]()

    def remove(self, sid):
        i = self.index(sid)
        if i < 0:
            return
        self.sessions.pop(i)
        if self.sel == sid:
            if self.sessions:
                self.sel = self.sessions[min(i, len(self.sessions) - 1)].sid
            else:
                self.sel = None
        if self.hi == sid:
            self.hi = self.sel
        if self.large and self.large["hi"] == sid:
            self.large["hi"] = None
        if self.ann and self.ann["sid"] == sid:
            self.ann = None
        self.keep_visible()

    # ------------------------------------------------------------ the session
    def to_session(self, k):
        s = self.cur()
        self.snapshot_off()  # S4: a key that would reach the session returns to live
        if not s or not s.takes_input() or s.acquiring:
            return
        self.sel_text = None  # a key that reaches the session ends a selection (#1298)
        s.scroll = 0
        if k == "enter":
            cmd = s.input
            prompt = "".join(t for t, _ in s.lines[-1]) if s.lines else "$ "
            s.lines[-1] = data.segs(prompt + cmd)
            s.lines += self.fake_shell(cmd)
            s.lines.append(data.segs(prompt))
            s.input = ""
        elif k == "backspace":
            s.input = s.input[:-1]
        elif k == "ctrl+c":
            prompt = "".join(t for t, _ in s.lines[-1]) if s.lines else "$ "
            s.lines[-1] = data.segs(prompt + s.input + "^C")
            s.lines.append(data.segs(prompt))
            s.input = ""
        elif k.startswith("ctrl+"):
            s.input += "^" + k[5:].upper()
        elif len(k) == 1:
            s.input += k
        elif k == "tab":
            s.input += "    "

    def fake_shell(self, cmd):
        c = cmd.strip()
        if not c:
            return []
        if c == "ls":
            return [data.segs(("src", data.B), "  ", ("docs", data.B), "  Cargo.toml  README.md")]
        if c == "clear":
            s = self.cur()
            s.lines = []
            return []
        if c in ("date",):
            return [data.segs("Thu Dec 17 12:04:31 UTC 2026")]
        if c.startswith("echo "):
            return [data.segs(c[5:])]
        return [data.segs("bash: %s: this is a made-up shell (prototype)" % c.split()[0])]

    def paste(self, text):
        m = self.modal()
        if m == "ann":
            return self.ann_paste(text)
        if m == "palette":
            return self.palette_type(text.replace("\n", " "))
        if m == "start":
            from . import start
            for ch in text.replace("\n", " "):
                start.key(self, ch)
            return
        if m == "large":
            return self.large_type(text.replace("\n", " "))
        if m == "keys" and not self.keys["capture"]:
            return self.keys_type(text.replace("\n", " "))
        if m:
            return
        if self.focus == "drawer":
            return
        s = self.cur()
        if s and s.takes_input():
            if self.prefix_pending:
                s.input += "^]"
                self.prefix_pending = False
            s.input += text.replace("\n", "⏎")

    # ------------------------------------------------------------ the one dispatcher
    def key(self, k):
        if self.exiting:
            return
        if self.send_next:
            self.send_next = False
            self.to_session(k)
            return
        if self.prefix_pending:
            self.prefix_pending = False
            if k == PREFIX:
                if not self.modal():
                    self.run("session.send_prefix")
                return
            cid = self.command_for(k, prefixed=True)
            if cid:
                self.run(cid)
                return
            cid = self.command_for(k, prefixed=False)
            if cid:
                if self.mode == "direct":
                    if not self.modal():
                        self.to_session(k)  # prefix, then that key: only the key
                else:
                    self.run(cid)
                return
            if not self.modal() and self.focus == "session":
                self.to_session(PREFIX)
                self.to_session(k)
            return
        if k == PREFIX:
            self.prefix_pending = True
            return
        m = self.modal()
        # an element's own key wins inside it: in the editor Ctrl+R reverts
        # the field, not Direct mode's Rename session (2026-12-18)
        if m == "ann" and "local " + k in self.bindings["session.revert_field"]:
            self.run("session.revert_field")
            return
        if self.mode == "direct":
            cid = self.command_for(k, prefixed=False)
            if cid:
                self.run(cid)
                return
        if m == "confirm":
            return self.confirm_key(k)
        if m == "palette":
            return self.palette_key(k)
        if m == "keys":
            return self.keys_key(k)
        if m == "links":
            return self.links_key(k)
        if m == "start":
            from . import start
            return start.key(self, k)
        if m == "large":
            return self.large_key(k)
        if m == "ann":
            return self.ann_key(k)
        if self.snapshot:
            self.snapshot_off()  # S4: a key past the commands returns to live
        if self.focus == "drawer" and self.drawer in ("small", "rail") and not self.hidden_all:
            return self.drawer_key(k)
        s = self.cur()
        if s and s.kind == "shell" and s.ctl != "here" and k in ("t", "T") \
                and "local t" in self.bindings["session.take_control"]:
            self.run("session.take_control")
            return
        self.to_session(k)

    # ------------------------------------------------------------ scenes (prototype only)
    def scene(self, name):
        S = self.sessions
        if name == "attention":
            cand = [s for s in S if s.sid != self.sel and s.kind == "shell" and self.status(s) != "Needs attention"]
            if not cand:
                cand = [s for s in S if s.kind == "shell"]
            if cand:
                s = cand[0]
                s.status = "Needs attention"
                s.attention_at = self.now()
                if not self.viewed(s):
                    self.toast("attention", self.session_parts(s), "yellow", s.sid)
        elif name == "link":
            r = self.relays.get("laptop")
            if r:
                if r.state == "Linked":
                    r.state, r.reason, r.next = "Link lost", "the relay stopped answering", "dialling again in 12 s"
                    self.toast("notice", [("laptop: Link lost", "")], "bright-black")
                else:
                    r.state, r.reason, r.next = "Linked", "", ""
        elif name == "ends":
            cand = [s for s in S if s.kind == "shell" and not s.machine and s.sid != self.sel] or \
                   [s for s in S if s.kind == "shell"]
            if cand:
                s = cand[0]
                ok = s.sid % 2 == 0
                s.status = "Succeeded" if ok else "Failed (exit 1)"
                s.kind, s.ctl = "final", "none"
                s.lines.append(data.segs(("Done.", data.G) if ok else ("error: 3 tests failed", data.R)))
                if not self.viewed(s) or True:
                    self.toast("outcome", self.session_parts(s), "green" if ok else "red", s.sid)
        elif name == "deleted":
            cand = [s for s in S if s.sid == self.sel] or S
            if cand:
                s = cand[0]
                s.gone = True
                s.kind, s.ctl = "final", "none"
                s.status = "Disconnected"
                self.notice = ("Session no longer exists", self.now() + 3600)
        elif name == "annotated":
            s = S[0] if S else None
            if s:
                s.note = s.note + "\nAsk Sam before killing it." if "Sam" not in s.note else "Deploys from main."
                s.color = "magenta" if s.color != "magenta" else "cyan"
                if self.ann and self.ann["sid"] == s.sid:
                    a = self.ann
                    if a["field"] == 2:
                        a["msg"] = "Changed on another monitor"
                    else:
                        a["note"] = s.note
                    if a["field"] == 1:
                        a["msg"] = "Changed on another monitor"
                    else:
                        a["colour"] = s.color
        elif name == "new":
            if data.NEW_SESSIONS:
                n, t, st, c, m = data.NEW_SESSIONS.pop(0)
                S.append(data.Session(n, t, st, c, m, lines=["$ "]))
        elif name == "elsewhere":
            s = self.cur()
            if s and s.kind == "shell":
                s.ctl = "elsewhere"
                s.viewed_elsewhere = True
        elif name == "overflow":
            for s in S[:5]:
                self.toast("attention", self.session_parts(s), "yellow", s.sid)
        elif name == "savefail":
            self.save_fails = True
        elif name == "pairagain":
            r = self.relays.get("yak")
            if r:
                r.state = "Pair again" if r.state != "Pair again" else "Linked"
                if r.state == "Pair again":
                    self.toast("notice", [("yak: Pair again", "")], "bright-black")
        elif name == "store":
            self.toast("notice", [("relay changes not followed: ~/.climon2/relays.toml: permission denied", "")],
                       "bright-black")
