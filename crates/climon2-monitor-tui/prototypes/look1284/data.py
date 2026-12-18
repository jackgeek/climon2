"""PROTOTYPE: made-up sessions and relays. Nothing here is real."""
import itertools

G, B, M, Y, R, D = "32", "34", "35", "33", "31", "90"

_ids = itertools.count(1)


def segs(*parts):
    """A line of output: segs(("text", sgr), ...) or a plain string."""
    return [p if isinstance(p, tuple) else (p, "") for p in parts]


class Session:
    def __init__(self, name, title, status, color=None, machine=None, note="", lines=None,
                 kind="shell", ctl="here", annotations=True, clip=0, cut=False, order=0, takes_mouse=False,
                 wrapped=(), alt=False):
        self.sid = next(_ids)
        self.name, self.title, self.status = name, title, status
        self.color, self.machine, self.note = color, machine, note
        self.lines = [l if isinstance(l, list) else segs(l) for l in (lines or [])]
        # shell: takes input; final: ended, read-only history; down: its link
        # is lost, read-only history; toolarge: the placeholder for a screen
        # too large; waiting: Starting / Awaiting resources, nothing to show
        self.kind = kind
        self.takes_mouse = takes_mouse  # the program asked for mouse reports (vim, htop…)
        # rows the program's line went on from (soft-wrapped): the next row
        # continues it. Never reflowed: a row wrapped at an older, narrower
        # width stays that wide (#1298)
        self.wrapped = set(wrapped)
        self.alt = alt            # on the alternate screen: no history to scroll
        self.ctl = ctl            # here | elsewhere | none
        self.annotations = annotations
        self.clip = clip          # bytes of the session's last copy (OSC 52)
        self.cut = cut            # older history was discarded
        self.input = ""
        self.pending = None       # Terminating, then Removing
        self.gone = False         # proven gone (deleted elsewhere)
        self.attention_at = 0
        self.scroll = 0           # rows scrolled back into history
        self.acquiring = 0        # frames left showing Acquiring / Restoring
        self.viewed_elsewhere = False

    def label(self, machine=False):
        core = f"{self.name} • {self.title}" if self.name else self.title
        return (self.machine + ": " + core) if machine and self.machine else core

    def shown_status(self, relays):
        if self.pending:
            return self.pending
        if self.machine:
            r = relays.get(self.machine)
            if r and r.state not in ("Linked",):
                return {"Disconnected": "Disconnected", "Pair again": "Disconnected"}.get(r.state, r.state)
        return self.status

    def takes_input(self):
        return self.kind == "shell" and self.ctl == "here" and not self.pending and not self.gone


class Relay:
    def __init__(self, name, state, version, addr, last, fp, paired, reason="", next_=""):
        self.name, self.state, self.version, self.addr = name, state, version, addr
        self.last, self.fp, self.paired, self.reason, self.next = last, fp, paired, reason, next_


def log_lines():
    out = []
    for i in range(240):
        warn = i % 17 == 0
        out.append(segs(("12:0%d:%02d " % (i % 10, i % 60), D), ("WARN" if warn else "INFO", Y if warn else G),
                        " request %d handled in %dms" % (1000 + i, (i * 7) % 93)))
    return out


# a long line the program wrote while the session was 40 columns wide: it
# soft-wrapped there, and stays so (the model is never reflowed) (#1298)
_NET = "  ➜  Network: http://192.168.1.20:5173/?session=3f9c2a71-b6e4-4d0e-9a51-7c2e8b1d4f60&view=full"
NETWORK = [_NET[i:i + 40] for i in range(0, len(_NET), 40)]


def make_sessions():
    return [
        Session("api", "vim notes.txt", "Needs attention", "cyan", "laptop",
                note="The api is currently under development", clip=214, lines=[
                    "$ ls", segs(("src", B), "  ", ("docs", B), "  Cargo.toml  README.md"),
                    "$ cargo build", segs("   ", ("Compiling", G), " climon2-web v0.1.0"),
                    segs("    ", ("Finished", G), " dev profile in 4.2s"), "$ "]),
        Session(None, "cargo test --workspace", "Running", lines=[
            segs("   ", ("Compiling", G), " climon2-vt v0.1.0"),
            segs("     ", ("Running", G), " unittests src/lib.rs"), "",
            "running 412 tests", "." * 60, "$ "]),
        Session("web", "npm run dev", "Running", "magenta", "laptop", note="Port 5173.", lines=[
            segs("  ", ("VITE", M), " v6.0.1  ready in 212 ms"), "",
            "  ➜  Local:   http://localhost:5173/"] + NETWORK + ["$ "],
                wrapped=range(3, 3 + len(NETWORK) - 1)),
        Session("dash", "btop", "Running", "blue", kind="toolarge", ctl="none"),
        Session("logs", "tail -f server.log", "Idle", "yellow",
                note="Long scrollback: scroll to the top to see the cut.", cut=True,
                lines=log_lines() + ["$ "]),
        Session("deploy", "./deploy.sh staging", "Succeeded", "green", kind="final", ctl="none", lines=[
            "Uploading… done", "Migrating… done", segs(("Deployed staging in 48s", G))]),
        Session(None, "make all", "Running", machine="buildbox", kind="down", ctl="none", lines=[
            "$ make all", "cc -O2 -c main.c", "cc -O2 -c vt.c"]),
        Session("データベース", "psql prod", "Acknowledged", "black", ctl="elsewhere",
                note="本番のデータベース。触る前に聞いて。", lines=[
                    "prod=# select count(*) from sessions;", " count ", "-------", "  4096", "prod=# "]),
        Session("tests", "pytest -x tests/integration/test_relay_failover.py", "Starting", "bright-yellow",
                "yak", kind="waiting", ctl="none", annotations=False),
        Session(None, "make test", "Failed (exit 2)", "red", kind="final", ctl="none", lines=[
            "$ make test", segs(("make: *** [test] Error 2", R))]),
    ]


def make_relays():
    rs = [
        Relay("buildbox", "Link lost", "0.9.0", "10.0.0.7:7222", "2026-12-16", "5f2c 91ab 0d3e 77c4",
              "2026-11-30", "the relay stopped answering", "dialling again in 12 s"),
        Relay("laptop", "Linked", "0.9.1", "laptop.lan:7222", "2026-12-17", "91d0 4be2 77aa 0c15", "2026-12-03"),
        Relay("yak", "Linked", "0.9.1", "yak.lan:7222", "2026-12-17", "c3a1 5e08 b9f2 6d47", "2026-11-12"),
    ]
    return {r.name: r for r in rs}


NEW_SESSIONS = [
    ("htop", "htop", "Running", "bright-green", None),
    (None, "ssh deploy@prod", "Idle", None, "laptop"),
    ("notes", "nvim ~/notes/today.md", "Running", "bright-magenta", None),
]
