# PROTOTYPE: the rest of the web view's look

Throwaway. It answers one question for
[Shape the lost-connection bar, the notification switches, the pairing pages and the rest of the web view's look](https://github.com/jackgeek/climon2/issues/1139):
where the pieces of the web view that were still undrawn sit, and what they
look like. Nothing here is production code.

One page in the two agreed layouts: the phone layout under 700 px
([#241](https://github.com/jackgeek/climon2/issues/241), variant B there) and
the wide layout at or above it
([#916](https://github.com/jackgeek/climon2/issues/916), variant C there).
Three variants of the new pieces, and a fourth that is the owner's pick from
them, switched with `?variant=A`, `B`, `C` or `D`, or the yellow pill on the
right edge. D also has the terminal in JetBrains Mono, a 1px border on every
status without a fill (all variants), and the sessions in the agreed order.

| Variant | Lost-connection bar | What is marked stale, and how | Notifications, paired browsers, pairing | Pairing page | Machine badge |
|---|---|---|---|---|---|
| A | On top, pushing the page down; says when it tries next | Sidebar, header, strip and toasts dimmed | One **Browsers** dialog (a sheet on a phone), like the links dialog | One card, a box per character | Outlined pill |
| B | At the bottom; on a phone it takes the key row's place | Hatched, each with an `as of` time; a banner over the session | A **Settings** panel from the right with four sections; a fourth tab on a phone | Three numbered steps, one field | Filled chip |
| C | Floats over the top edge, nothing moves; a frame round the page; says how long it has been lost | Everything grey, with an `as of` time | No panel: a bell in the toolbar, the rest are commands | Looks like the terminal | Tab with a mark |
| D | **The owner's pick (2026-12-16), and the default.** Wide: C's floating bar and frame, saying when the last update was. Phone: A's bar on top | Wide: B's hatched sidebar, the rest dimmed. Phone: dimmed | B's Settings panel; on a phone a Settings sheet, not a fourth tab | A's card | B's filled chip |

Variant D then took a long run of changes from the owner on 2026-12-16 and 17,
and is what the ticket's closing comment records: the side panel's rows and
heading, the header and its folding, the links marks, the Settings panel, the
annotations editor and its 16 colours, the rectangle selection in the copy
panel, where the keyboard is (the session or the rest of the page), and no
zoom on a phone. Variants A, B and C were not kept up with those changes.

The pill's **Scenes** puts the page into a state: every close reason of the
connection, what happens when notifications are turned on, events (a session
toast, a link toast, a browser paired, the session taken elsewhere), and the
pages a browser without a credential sees. **Aa** changes the terminal's font
between the system's, JetBrains Mono and Adwaita Mono (Iosevka's shapes); `ⓘ`
shows the page's state, with the terminal's size in the chosen font. A tap on
the pill's label folds it away.

Also drawn, the same in every variant: the links dialog (a table on a wide
screen, cards on a phone) with its pair, naming and edit forms and the masked
PIN; the links slot in the wide header and the phone's `○` with its count;
pairing a browser from a web view (the code, a real QR code of a made-up
address, the check number); the annotations drawer's grip, Revert and message
line, and the phone sheet's Done; `Older history is not shown` (session
`logs`, scrolled to the top); the too-large placeholder (session `dash`); a
real web app manifest and three icon sketches.

Real: xterm.js 6.0.0 (from `../web-view-mobile/vendor`), the layouts, the
fonts. Fake: sessions, relays, paired browsers, the connection, the browser's
permission prompt and its notification (both outlined in yellow dashes), every
address and code.

## Run

```sh
python3 -m http.server -d prototypes 8139 --bind 127.0.0.1
```

Then open `http://127.0.0.1:8139/web-view-look/?variant=A`. For a phone, bind
an address the phone can reach. `?layout=phone` or `?layout=wide` forces a
layout whatever the width.

`?state=` opens a page: `pair`, `refused`, `nostart`, `insecure`, `manifest`.
`?do=` runs steps after load, for screenshots:
`?variant=B&do=conn:lost30,run:web.browsers`. `?hold` keeps toasts on screen.

## Fonts

`fonts/` holds JetBrains Mono (regular and bold, SIL Open Font License) and
Adwaita Mono (regular, SIL Open Font License), each with its licence beside it.

## Logo

`logo.webp` is the whole logo from `assets/climon2.png` at 900 px (59 KB), for
the screen shown on every load. The sidebar is headed with the plain text
`c2`. Add `?nosplash` to skip the load screen, and `?hl=0` to `3` to try the
other highlights for the wide lists (1, a blue fill, is the default).

## Zoom on a phone

The phone layout cannot be pinched or double-tapped to zoom, and does not zoom
in when a field takes the focus. Whether it can is to be a `config.toml`
setting, off unless set; its name is for the configuration ticket. Add
`?zoom=on` to try the layout with zoom allowed.

## A long list of sessions

`?sessions=<n>` adds made-up sessions up to `n` in all (200 at most), to try a
long list. Scenes has the choices 7, 25 and 60.

## Another prefix

`?prefix=<key>` tries another prefix, for example `?prefix=Ctrl%2BA`,
`?prefix=Ctrl%2BSpace` or `?prefix=Ctrl%2B^`. The key row's prefix button and
every place that names the prefix follow it.

## Scripted checks

`?do=` runs steps after load, separated by commas, for screenshots and
checks: `run:<command>`, `act:<action>`, `sel:<n>`, `conn:<state>`,
`colour:<token>`, `type:<text>`, and `press:<key>` for a key press on the
control that has the keyboard (write `%2B` for `+`, as in
`press:Ctrl%2B]`). When the steps end, `<body data-focus-now>` names that
control. `?hold` and `?nosplash` keep the page still for a screenshot.

For the phone's keyboard and key row: `kb` taps the keyboard button,
`k:<button>` taps a key row button, `close` closes the sheet, and
`<body data-kbd>` then says whether a field has the cursor. For the key row's
editor in Settings: `sec:keyrow` opens its tab, `kr:<key>` taps a key,
`kract:left|right|out|in|reset` presses a button, `drag:<key>><key>` drags one
key onto another, `see:<id>` scrolls to an element, and `<body data-row>` holds
the row's order.
`wheel:<deltaY>` turns the mouse wheel over an open list, and
`<body data-hi>` names the highlighted row.

## The key row's editor

Settings has a **Key row** tab. On a phone the Settings sheet shows one tab at
a time, and its strip of tabs scrolls sideways. Tap a key,
then tap where it should go, or drag it: along the row, into it from "Not in
the row", or out of it. The buttons move the
picked key one place, take it out of the row or add it. The sessions button and
Settings can move but stay in the row. The prototype keeps the row in memory:
a reload brings the default back.

## Icons and look

The icons are Fluent UI System Icons (Microsoft, MIT licence). `icons.js` holds
the path data of the ones used, taken from `@fluentui/react-icons` 2.0.334 as
installed with climon 1, and `ic(name, size)` in `look.js` draws one inline.
A product that ships them must ship their licence text too. The last section
of `look.css`, the polish pass, sets surfaces, spacing and controls in the
manner of Fluent's dark theme; the terminal's colours and the status colours
are unchanged.
