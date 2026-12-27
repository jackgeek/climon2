# Glossary changes

The terms the redesign adds to, changes in and removes from `/GLOSSARY.md`,
settled with the owner on 2026-11-30 in
[Settle the redesigned TUI's terminology](https://github.com/jackgeek/climon2/issues/605).
Apply them, through the `domain-modeling` skill, in the change that specifies
the redesign; until then the design files use these terms already.

The [owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)
(2026-12-11) retired **Annotations drawer** in favour of **Annotations
editor**, because annotations are no longer edited in a drawer of their own.

Specifying the TUI's web view look
([#1455](https://github.com/jackgeek/climon2/issues/1455)) renamed
**Placeholder** to **Take control screen**, redefined **Placeholder** as an
empty field's text, and added **Area**, **Text selection** and **Snapshot
mode**. Those are applied to `/GLOSSARY.md` already.

Layout and implementation words stay out of the glossary: viewport, layer,
z value, chrome, prefix command and "keys in one place".

## Remove

- **Selector**: replaced by **Sessions drawer**.
- **Key introduction**: replaced by **Key bindings screen** and the first-run
  toast.

## Change

Under "Attachment and control":

```markdown
**Take-control key**:
The configurable key that takes control of the selected session while the take control screen shows, in the monitor and in `c2 attach`; a plain t by default.
_Avoid_: Space-to-control, hotkey
```

In **Viewing** and **Deferred acknowledgement**, "the selector" becomes "the
sessions drawer".

## Add

Under "Attachment and control", in place of **Selector** and
**Key introduction**:

```markdown
**Selected session**:
The one session a monitor presents, whose status, label and annotations its status drawer shows.
_Avoid_: Active session, current session, focused session

**Drawer**:
A framed panel of a monitor that slides in from an edge of the host and either shrinks the selected session's area or covers it.
_Avoid_: Pane, sidebar, panel, menu

**Status drawer**:
The drawer that shows the selected session's label, status, control and key mode.
_Avoid_: Top drawer, header, title bar

**Status bar**:
The single row that shows what the status drawer would, when chrome is off or the host is too short for the status drawer.
_Avoid_: Top row, header

**Sessions drawer**:
The drawer that lists every session row a monitor tracks, either small (title and status, shrinking the selected session) or large (every column and a search, covering it).
_Avoid_: Selector (its former name), session list, sidebar, menu, switcher, left drawer

**Highlighted row**:
The row in the sessions drawer that Enter, Delete and the arrow keys act on, which may differ from the selected session.
_Avoid_: Selected row, cursor, focus

**Annotations editor**:
The status drawer or status bar grown downward over the selected session, where a user edits a session's annotations.
_Avoid_: Annotations drawer (its former name), bottom drawer, details drawer, properties

**Command**:
A named action of a monitor, with a stable ID, reachable from the command palette and by its key bindings, the same in the monitor and the web view.
_Avoid_: Action, shortcut, hotkey

**Key binding**:
A key assigned to a command.
_Avoid_: Shortcut, hotkey, keymap

**Command palette**:
The searchable list of every command, from which the user runs one.
_Avoid_: Command menu, launcher

**Key bindings screen**:
The list of every command with its key bindings, where the user remaps them.
_Avoid_: Help screen, key introduction

**Key mode**:
Whether a command's Ctrl or Alt key bindings run it directly (Direct) or only after the client escape prefix (Prefixed).
_Avoid_: Input mode, mode 1, mode 2
```

Under "Sessions", after **Host**:

```markdown
**Host query**:
A query the monitor sends its host for itself at start-up, for colours or the keyboard protocol, never on a session's behalf.
_Avoid_: Probe (a client's check for a live session daemon), terminal query
```

Under "Status and attention":

```markdown
**Toast**:
A monitor's brief framed notice, one at a time, raised by attention, a final outcome, a copy or the first run; it never covers what it reports on.
_Avoid_: Notification (the host's desktop notice), popup, banner
```

A new section, "Annotations", after "Status and attention". **Applied** to
`/GLOSSARY.md` with the `annotations-v1` specification
([#607](https://github.com/jackgeek/climon2/issues/607)), which links these
terms; the rest of this page is not yet applied:

```markdown
**Annotations**:
A session's name, colour and note, set by the user from any monitor and held by its session daemon for the session's life; never part of session metadata.
_Avoid_: Details, labels, tags, metadata

**Session name**:
A user's short name for a session, shown before its title.
_Avoid_: Title (what the session's program sets), label (a row's title or command), alias

**Session colour**:
The colour a user gives a session, painting its name and, while it is the selected session, its title in the status drawer or status bar and every drawer's border.
_Avoid_: Tag, theme colour

**Session note**:
A user's free text about a session, edited in the annotations editor.
_Avoid_: Description, comment, memo
```
