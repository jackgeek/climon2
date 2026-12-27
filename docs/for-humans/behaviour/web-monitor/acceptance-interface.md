# Web monitor acceptance: the interface

The scenarios that show what a user sees and does in a
[web view](../../../../GLOSSARY.md#web-monitor): the two layouts, keys,
toasts, annotations, links, preferences and accessibility. The
[acceptance criteria](acceptance.md) define the columns, the layers, the
decision keys and the test tools.

A window narrower than `web.wide_from_px` gets the **phone layout**, and so
does a phone on its side: a touch-primary device whose screen has a side
shorter than 600 pixels, whatever the setting is. Any other window gets the **wide layout**. A **touch-primary** device is one the browser
reports as having a coarse pointer and no hover. The **key row** is the row of
buttons for keys that a phone's keyboard lacks. A **panel** is a part of the
page that opens over or beside the session. A **modal** panel takes every key
and tap until it closes.

## Layouts and panels

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WUI-01 | Cross the width threshold in both directions, one pixel at a time, with a search typed and a row highlighted. Make a wide device touch-primary. Turn a phone on its side. Change the setting. | Width chooses the layout, but a phone keeps the phone layout on its side. Touch alone adds the key row and makes key bindings view-only. The search, highlight and target survive. The saved wide layout is not overwritten. | WD, BH, C17 | Page |
| WUI-02 | In the wide layout collapse, expand and drag the sidebar, open the large list, and hide all drawers. Run Open sessions drawer with the sidebar expanded and the keyboard in the session, with the keyboard in it, with it collapsed, with all drawers hidden, and with a saved choice of a closed sidebar. Give the session a colour, change it and take it away, and lose the connection. | The sidebar is expanded, closed, or collapsed to one circle for each session. A circle has its session's colour and holds the letter of its status, a click on it switches, and its hover title and accessible name give the session's label and its status in full. Open sessions drawer collapses an expanded sidebar that has the keyboard, and the session has the keyboard then. In every other state it shows the sidebar expanded, with the keyboard in it. It never closes the sidebar: only Hide all drawers hides it. The large list covers the session and closes back without a resize. A closed sidebar and hidden drawers each leave a way back, and the key row stays. The session is resized once, when a movement has settled. A frame 8 pixels wide is round the session in its colour. It takes no room from the columns and rows, is not seen without a colour, never changes the session's size, and is grey while the connection is lost. The phone layout has none. | WD, BH, LK16-18, LK24, F9, TL3, TL8 | Page |
| WUI-03 | Narrow a wide window until the header has no room for its parts, then widen it, a pixel at a time. | The links slot and the buttons fold onto a second row together, and the panels' headings grow with it. At no width does the header fold and unfold repeatedly. | LK16, LK20-21 | Page |
| WUI-04 | In the phone layout open each panel, with the on-screen keyboard up and down. Tap outside. Swipe along the strip. Open Sessions, Commands and Keys. Have the on-screen keyboard leave less room than the key row and the strip need. In a web app of an iPhone's Home Screen turn the phone, then open the keyboard. | Everything is reached from the bottom of the screen. Each panel is a sheet, those three share tabs, and a tap outside closes the top one and does nothing else. Opening a sheet puts the keyboard away, and closing it does not bring the keyboard up. On a touch device choosing a session does not bring it up either, in both layouts. What is wrong with a session is on its row of the sessions list, and by default not on the strip. The swipe selects the next or previous session. With too little room for both the strip gives way and the key row is whole; the strip is back once there is room. After the turn both are above the keyboard still. | MB, BH, LK6, LK29 | Page |
| WUI-05 | Show rows for sessions of every status, named and unnamed, with and without a colour, local and remote. Select one and highlight another. Reorder them by new events. | Rows are in the monitor's order, all one height, with the status as a pill of text in the agreed [colours and letters](#status-colours-and-letters). Selection and highlight are told apart. A row keeps its identity when it moves. A highlighted row that vanishes is not replaced by its neighbour until the user moves, unless this user deleted its session: then the row at its place is highlighted, else the one before it. | BH, LK18-19, LK23, TL8 | Page |
| WUI-06 | Search the sessions list and the palette with shared cases, pasted text and no match. | Results equal the monitor library's for the same cases. Sessions are never reordered by the search, and commands are ranked as the TUI ranks them. A pasted line is text, never a command. | BH, W3 | Contract, Page |
| WUI-07 | Set `web.header.items` and `web.strip.items` to nothing, to an empty list, and to some items with widths. Make the label too long. | Unset gives the defaults and an empty list hides all seven. Items show in the given order and are cut and dropped in the agreed order. A pending prefix, the way to Sessions and Commands, and the lost-connection bar cannot be hidden. | BH, C17, C21 | Page |
| WUI-08 | Open every panel and close it by its button, Escape and a tap outside. Open a confirmation over one. | Every panel with a heading has one close button at its top right. Cancel appears only where something is abandoned. A tap outside never passes through to what is under it. | WD, LK29, BH | Page |
| WUI-09 | Open Settings in both layouts and visit each tab. Turn the serving machine's notification setting off, and have the browser refuse permission. | One panel with five tabs, docked when wide and a sheet of constant height on a phone. The notification switches are followed or replaced by the one right message. | LK6-8 | Page |
| WUI-10 | Load the page with the script delayed and with it missing. | The load screen shows before any script runs, holds for a second and fades. With no script the document says that climon2 could not start and what to do. The manifest gives the agreed name, display and icons. | LK11, LK14-15, A15 | Page |
| WUI-11 | Compose text of several lines. Insert, cancel, go back and forward through earlier ones, switch session, and reload. | Insert sends the text as one paste with no Enter at its end. Cancel keeps the draft. History is kept for each session in the page's memory only, and a reload ends it. | MB, F11 | Page |
| WUI-12 | Edit the key row by tapping, dragging and with the buttons. Remove a key, add F5, try to remove Settings, and reset. Put an unknown name in the file. | The row changes at once in every open web view. Settings can move and not leave. Unknown names are skipped and the fixed button is put back. There is no Paste key. | LK48-52, C32-35 | Page |
| WUI-13 | Change the font size in each layout and reload. | Only the session's text changes, within 6 to 40 pixels, with one value for each layout. The holder resizes the session once. | LK25, C28, C30, AC36 | Page |
| WUI-14 | Raise and clear attention in several sessions, local and remote, shown and not shown. | The page's title is `🔗 climon2 (n)` while n connected sessions need attention, and `🔗 climon2` while none do. It never holds session text. | AN43, TL4 | Page |
| WUI-15 | Run Toggle collapsed sessions drawer from the palette, from a key bound to it and by the sidebar's Collapse button, with the sidebar expanded, collapsed and closed, with the large list open and with all drawers hidden. Reload, and open the page in another paired browser. | Expanded and collapsed swap. A closed sidebar opens collapsed, and the large list closes to the collapsed sidebar. With all drawers hidden only the saved choice changes. The keyboard stays where it was, but moves from the large list into the collapsed sidebar. The choice is saved with the web view's preferences, so every web view and a reload have it. The command has no default key. | TL3, TL8, F1 | Page |

### Status colours and letters

Only `Needs attention` is a solid pill. `Running` is on a quiet fill of its
colour, and every other status is coloured text. The colours are the defaults
of the TUI's labels, and the letters are those of its collapsed sessions
drawer. The page's theme sets the exact shades, within the contrast that
WACC-07 asks for.

| Status | Colour | Letter |
|---|---|---|
| Needs attention | yellow, solid | `N` |
| Acknowledged | cyan | `A` |
| Running | green, on a quiet fill | `R` |
| Idle | white | `I` |
| Failed | red | `F` |
| Succeeded | green | `S` |
| Starting | bright black | `B` |
| Awaiting resources | bright black | `W` |
| Unavailable | red | `U` |
| Disconnected, of a session or of a link the user disconnected | white | `D` |
| Link lost | red | `L` |
| Dialling | white | `L` |
| On hold | bright black | `H` |
| Relay full | bright black | `Q` |
| Upgrade | magenta | `G` |
| Terminating | red | `T` |
| Removing | bright black | `X` |
| Pair again, in the links dialog and its toast only | white | none |

A letter is black or white, whichever contrasts better with its circle.

## Keys

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WKEY-01 | Run the case file generated from the monitor library through the page's key routing: each mode, the prefix, the prefix twice, an unknown key after it, sent-through keys, and a pending prefix when the target or control changes. | The page does what the library says for every case. A prefix never times out. A key that runs a command is never also typed. | W3, BH, F3 | Contract, Page |
| WKEY-02 | In a real browser press the default keys in each mode, and a bound key that the browser also uses. In a text field of the page undo, redo, select all, cut and paste by their keys. | Each command runs and the browser's own action does not. In a text field the keys that edit its text are the browser's, and no command runs by them. The defaults are the monitor library's, the same key in both modes, and only Next and Previous session have two. The key bindings screen names the browser function that is replaced, and the keys the browser keeps for itself. | WD, BH, TL | Page, all |
| WKEY-03 | Search the key bindings screen, also with no match. Bind a key, bind one another command has, remove one and reset all, in one web view with another open. Try `Tab`, `Shift+Tab` and a key outside the shared vocabulary. Try it on a touch-primary device. | The search field shows `Search commands` while it is empty, finds what the palette's search finds, and says `No command matches` when nothing does. Both web views use the change at once and `keybindings.toml` holds it, so a TUI has it at its next start. A conflict asks first. Reset all says that it affects every web view and TUI. `Tab` and `Shift+Tab` are refused with `Tab moves between areas` and `Shift+Tab moves between areas`, and other keys with the TUI's reasons. The touch-primary screen is view-only. | F3-6, BH, MB, C25, TL10 | Web, Page |
| WKEY-04 | Start with a damaged entry in `keybindings.toml`. Make the file unwritable and bind a key. | The entry is ignored with the TUI's notice on the terminal, and the key bindings screen marks it, with no toast. The unsaved key works until the web monitor restarts, and the screen that changed it says that it could not be saved. | F17, F20 | Web, Page |
| WKEY-05 | On the key row tap a modifier once, twice and three times, then a key from the row and from the on-screen keyboard. | One tap arms it for one key, two lock it and three release it. The combination runs through the same routing as a pressed key. | MB, BH | Page |
| WKEY-06 | Run a command from the palette with the target deleted meanwhile, from a list with another row highlighted, and when it is unavailable. Run Take control with a live session shown. Look for the commands the web view does not offer. | The command acts on the session that was the target when the palette opened, or not at all. `Exit the monitor` and `Toggle chrome` are listed with a reason and do nothing, and so is Take control, with `Only on the take control screen`. The web view's own commands are there. Focus next area and Focus previous area are the monitor library's commands, under those names, with fixed keys. | BH, WD, C36-37, TL5-6 | Page |
| WKEY-07 | Jump to attention from a panel, from a confirmation and from the composer with a draft. Raise newer attention just before. | It goes to the newest session needing attention now, unwinds the panels, cancels the confirmation and keeps the draft. With none it says so and changes nothing. | BH | Page |
| WKEY-08 | On the take control screen, over retained history, before a session connects and in a space too small, press a key, hold one and paste. With a panel open, and with a session that cannot take input, press the prefix and then a key bound to nothing. Do the same with a session that takes input. | Each [dropped key](#dropped-keys) flashes the text named for its place, and nothing reaches a session. Nothing moves and no bell rings. The prefix and an unbound key give the notice `No command on Ctrl+5 then X`, naming the actual prefix and key, and no flash. A session that takes input gets both keys, with no notice. | TL | Page |

### Dropped keys

A **dropped key** is one meant for the session that goes nowhere. The reason
already on screen flashes, as in the TUI:

| Where | What flashes |
|---|---|
| The [take control screen](acceptance-sessions.md#the-take-control-screen) | Its text |
| [Retained history](acceptance-sessions.md#retained-history) | The banner |
| A session not yet connected | `No terminal content is available.` |
| A space too small | `Terminal too small` |

A flash lasts 350 ms on the page's clock. Only one shows at a time: a key
during it neither restarts nor lengthens it, and a paste counts as one key.
While the web view connection is lost, the lost-connection bar flashes
instead, as WLOSS-03 says.

## Toasts

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WTOAST-01 | Raise events for three sessions and two more with two web views open. Dismiss one, tap one, and view one. | One toast at a time from one queue of three, then one `More events occurred. Check sessions list`. A dismissal removes it in both web views and acknowledges nothing. A tap goes to its session, or to the links dialog for a link toast. | H11, BH, RL | Web, Page |
| WTOAST-02 | Show a toast on the test's clock: in one visible web view, in one with no room, in a hidden one, and with a confirmation where it would go. | It shows for three seconds from its first full display, at the agreed place. It never covers a confirmation, a field in use or the control under a finger. One web view without room delays nobody else. Nothing is replayed to a web view that returns. | BH | Web, Page |
| WTOAST-03 | Interrupt an ordinary toast with the announcement of a pairing, a revocation, an expiry and an added passkey, with the queue full. | The announcement shows first in every web view entitled to it. The interrupted toast returns for a full three seconds with no second bell. | BH, D18 | Web, Page |
| WTOAST-04 | Turn the bell on and raise attention, an outcome and a notice in a focused, an unfocused and a hidden web view. Have the browser refuse the sound. | One short sound for the first two in the focused view only. No sound is made up later. The refusal is explained. The bell changes nothing about notifications. | BH, N15 | Page |

## Annotations

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WANN-01 | In the wide layout open the editor on the selected session and on a highlighted one. Type in the session, then in a field, then run a command by its key. Click in the session. Lose control meanwhile. | The drawer shortens the session, which stays live and controlled. It is viewed only while the session has the focus. The heading names its session. On a row that is not selected it selects nothing, and closes, saving, when the focus leaves. Commands still run from a field, and every other key is text for the field. The click saves and moves the focus, and never reaches the program. Losing control changes nothing in the editor. | AN1-5, AN7, AN24, AN27, WD, LK32 | Page |
| WANN-02 | Switch session with a changed field, by Next in the field, by a row and by the attention jump. Then do it with a save that fails. | The field is saved and the drawer follows the selection, with the focus where the decision puts it. A failed save never delays the switch: the drawer stays on the old session with the draft and the error until the user settles it. | AN6, AN8-9, AN25, AN28 | Page |
| WANN-03 | Drag the drawer's height past its limits and reload. | It stays between the smallest size and half the column, resizes the session once, and is remembered. Whether it was open is not. | AN10-12 | Page |
| WANN-04 | Change a name and a note and leave by every way the decision lists, and by switching to another window. Press Revert. | Only the changed field is sent, when the focus leaves it or the editor closes. Leaving the window sends nothing. Revert restores the stored value. There is no Save button. | AN14-16, LK33 | Page |
| WANN-05 | Change a field elsewhere while editing it, and one not being edited. Save from two web views. | The field being edited shows the new value at once, in place of the draft and with no message. Revert restores the new value, and leaving the field sends nothing unless the user changes it again. The other field updates in place. The last save wins. | AN17, TL2 | Web, Page |
| WANN-06 | Type and paste up to 64 characters and 4,096 bytes, and one over, also through an input method and with control characters. Send the same from a browser stand-in. | The page and the web monitor apply the daemon's limits alike. In the page, a key past the limit is ignored, and so is text from an input method that does not fit. A paste is cut to the longest start that fits, on whole characters. None of these shows a message. The web monitor refuses what is over a limit, and its error names the field and never the value. | AN18, AN42, TL1 | Web, Page |
| WANN-07 | Choose colours by click, tap and a held arrow key with slow answers. Fail one. Change it elsewhere. | Each choice is saved at once. While one is unanswered no other is sent, and then only the latest. A failure puts the picker back on the stored colour. The sixteen colours and none are in the agreed two rows and named in words. | AN19-22, LK35 | Page |
| WANN-08 | On a phone open the sheet for the selected session and from a row, fill it, and close it by a tap outside, the attention jump and a toast. | The sheet is modal, never resizes the session and grows with the note up to the keyboard. Every way out saves. Opening it from a row selects nothing. | AN3, AN13, AN29-31, LK32 | Page |
| WANN-09 | Lose the connection with a draft, with a save in flight, and for over ten minutes. Change the value elsewhere before reconnecting. | The draft stays, marked `Not saved`, and nothing is sent by itself on return. A save in flight counts as done only if the stored value equals the draft. At ten minutes only the draft is left. Closing with unsaved text warns first. | AN32-37 | Page |
| WANN-10 | Remove the session with and without unsaved text. Cross the width threshold while editing. | Without a draft the editor closes or follows the selection. With one it stays read-only with the text selectable. The crossing keeps the session, the field and every draft. | AN38-39 | Page |
| WANN-11 | Have a session daemon stand-in send a name, a note and a colour outside every limit. | The browser receives each as not set. A colour reaches the page only as one of the sixteen known names. | AN41, LK36 | Web |
| WANN-12 | Read the attributes of every field the user types into. | Each asks the browser not to remember, suggest, correct or spell-check. | AN44 | Page |

## Remote sessions and links

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WLINK-01 | Show a session of this machine, one of each of two relays, and one whose relay is called `local`. Give a local session a name written to look like a machine's. | Every remote session's machine is drawn apart from session text, and a local session has none. The machine is a chip wherever it shows, toasts and the Delete confirmation included, except in the sidebar, where it is plain text in a place of its own. The links slot fills one mark, where the selected session comes from, and names it. The local session cannot be mistaken for a remote one, nor the other way round. | RL, LK18, LK20, LK26-27, TL7 | Page |
| WLINK-02 | Take a relay's link down and bring it back with its session selected, in both layouts. | The relay's mark turns red and is not told by colour alone. Its rows show the link's state, and the selected one shows retained history under the [banner](acceptance-sessions.md#retained-history) for a lost link, with the control text `Read-only`. The link toast shows the relay's chip and has the colour of the label its rows now show. No notification is sent. | RL, LK26, N15, TL6-7 | Page |
| WLINK-03 | Pair a relay from a web view with a wrong and a right PIN. Submit from a second web view meanwhile. Lose the connection while typing and after submitting. | The PIN is masked with no way to show it, is cleared on loss, and is in no storage or record. The field says that a transport's provider could see it. The second submit is refused with its form still filled. A submitted pairing finishes without the web view. | RL | Web, Page |
| WLINK-04 | Edit, disconnect, reconnect and forget a relay in both layouts. Forget one that another web view is editing. Tap outside the list, a form and a confirmation. | Each works as in the TUI, with a table when wide and expanding cards on a phone. The other web view is told that the relay is no longer remembered. A tap outside closes only the list and the confirmation. | RL, LK30 | Web, Page |
| WLINK-05 | Connect 16 web views to a web monitor linked to one relay. | The web monitor takes one of the relay's places. | RL | Web |
| WLINK-06 | With the links dialog closed, look for the relay commands in the palette and choose each. | None is unavailable for the dialog being closed: each shows its key there, such as `P in the dialog`. Pair opens the dialog on its form. Edit, Disconnect, Reconnect and Forget open it with the keyboard on that command, and nothing is done to a relay until the user chooses one there and presses it. | TL | Page |

## Preferences

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WPREF-01 | Change each preference in one web view with one of another browser open. Reload both. Pair a new browser. | Each change applies at once in every open web view, is saved to the one shared set, and is what the new browser gets. Nothing is saved in any browser. | F1-2, F8, C28-30, LK48 | Web, Page |
| WPREF-02 | Start with a file that is missing, not valid TOML, without a version, and with one field wrong. Add a field this release does not know. Then change a preference. | The first three give defaults. The wrong field alone takes its default. One terminal line and one record name the first problem. The file is not written until a choice changes, and the unknown field survives. Only the user can read it. | F12-13, F18, C28 | Web |
| WPREF-03 | Make the file unwritable and change a preference. | The web view that changed it says so in a toast and keeps the choice. | F19 | Web, Page |
| WPREF-04 | Load the page for the first time in a small window and a large one, with a keyboard and with touch. Turn key hints off. | The hint names the keys actually bound, or the way by touch, and how to leave the session. It counts as shown only once it was drawn in full, and then never shows again in any browser. | BH, AC13, C23 | Page |

## Accessibility

These run in headless Chromium. `axe-core`, the rules engine, runs in the
tests only. Nothing here shows what a screen reader says aloud.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WACC-01 | Run the rules engine over every panel and state in both layouts, the pairing pages included. Read the names, roles and states the browser gives assistive technology. | No rule of WCAG 2.2 level AA is broken except the one named departure, zoom on a phone. Every control has a name and a role, and no state is told by colour alone. | AC1-3, AC29, AC42, AC58-59 | Page |
| WACC-02 | Using only a keyboard, do everything that a pointer can do in the wide layout, and the same in the phone layout. | Every action has a way, the five in the decision's table included. | AC14-15 | Page |
| WACC-03 | Press Tab in the session. Leave it with the prefix then Tab, in both directions, with the sidebar expanded, collapsed and closed and with all drawers hidden. Press Tab from every other place until it wraps. Press Escape, and click a button and the session. | In the session every key goes to the session. In the wide layout leaving it, in either direction, moves to the expanded sidebar, whatever state the sidebar was in, and forgets a saved collapse. From there the same keys go round the areas in the agreed order. Leaving opens the annotations drawer, which closes on return. Outside, Tab never enters the session and nothing typed reaches it. Escape returns. The place that has the keyboard is always marked, and a click on a button does not move it. | LK38-45, AC12, AC19, C36, TL5 | Page |
| WACC-04 | Open and close every modal panel, also after its opening control is gone. | It takes the focus, keeps Tab inside, hides the rest of the page from keyboard, pointer and assistive technology, and gives the focus back where it was or to the session. | AC16-18, LK44 | Page |
| WACC-05 | Cause each announced event and several that are not announced. | Each lands once in a region of the agreed urgency: polite or assertive. New session output lands in none. | AC9, AC20-25, AC41 | Page |
| WACC-06 | Turn Screen reader mode on and off while a full-screen program redraws without end. | With it on, the visible rows are a list that can be read. Nothing else of xterm.js is exposed and its spoken region stays silent and bounded. With it off no row is exposed. The session's field describes how to copy, turn the mode on and leave, with the keys actually bound. | AC6-8, AC10-11 | Page |
| WACC-07 | Compute the contrast of all text, outlines and focus marks, stale parts and the sixteen colours included. Turn on minimum contrast with a program that draws dim text. | Text is at least 4.5 to 1 and outlines, states and focus marks 3 to 1. Minimum contrast brings the program's text to 4.5 to 1. | AC26-31, LK22-23 | Page |
| WACC-08 | Report that the user prefers reduced motion, then load, open panels, show toasts, lose input and blink the cursor. | Nothing slides, fades or blinks. The bar's flash and that of a [dropped key](#dropped-keys) are still marks. Without the preference the cursor blinks only when the program asks. | AC32-33, TL | Page |
| WACC-09 | Zoom a wide window to 200%, and set a width of 320 pixels. Turn phone zoom on and off. Focus every field in the phone layout. | Nothing is lost at either size. A phone zooms only with the preference on, at once, and focusing a field never zooms it. | AC34-35, LK46 | Page |
| WACC-10 | Measure every control in both layouts. Arm and lock each modifier. | Each control is at least 24 by 24 pixels and each key of the key row 40 by 40. Armed and locked each have a mark of their own and are in the button's name. | AC37-40 | Page |
