# Web monitor acceptance: protocol, sessions and recovery

The scenarios that show how a
[web view](../../../../GLOSSARY.md#web-monitor) and the
[web monitor](../../../../GLOSSARY.md#web-monitor) talk, how sessions are
shown, taken and typed into, how a clipboard copy reaches the browser, and
what happens when the connection is lost. The
[acceptance criteria](acceptance.md) define the columns, the layers, the
decision keys and the test tools.

Message names and close codes are those of the
[web view protocol](https://github.com/jackgeek/climon2/pull/1282). A
**restoration** is the full redraw that a `show` message opens. The
**holding web view** is the one that presents a session's live terminal; any
other with that session selected shows the **take control screen**, which has no
session content and a Take control button.

## Messages and versions

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WMSG-01 | Connect a browser stand-in and follow the opening. Send `hello` before signing in, send nothing after the challenge, and send a signature but no `hello`. | Nothing but the challenge is sent before `hello`. Then every state message comes once, and a `show` if there is a session to draw. A message out of turn closes with 4007. Each silence ends at 10 seconds on the test's clock. | B, M25, W10 | Web |
| WMSG-02 | In each direction send a message of 65,536 bytes and one byte over, an unknown type, an unknown and a missing field, a value out of range, invalid JSON, and a request number that goes backwards. | The message at the limit is accepted. Each other case closes with 4007 and nothing of it takes effect. Other web views are unaffected. The page shows an error and Reload, and does not retry. | B, M21, W4, L18 | Contract, Web, Page |
| WMSG-03 | List the monitor library's actions and the protocol's messages. Send every request once, with success and with each error it can have. Press Ctrl+Break in a session on Windows and in one that is not, and wherever else the keyboard can be. | Every action has exactly one message, except scrolling and a change of size. The test fails for an action with no message. The message for the library's Ctrl+Break is `break`: a program on Windows gets one Ctrl+Break for a press in its session, between the keys around it, and nothing happens anywhere else, then or later ([#2373](https://github.com/jackgeek/climon2/issues/2373)). Each request gets exactly one `result`, with an error from the closed list, and a report gets none. | B, LB, W10 | Contract, Page, Web |
| WMSG-04 | Connect a page one build behind: at sign-in, in the middle of a pairing, and just after it reloaded itself for that reason. | The socket closes with 4000 before any challenge, and a pairing request gets 409. The page reloads once. If the build still differs it stops and shows Reload, so it never reloads in a loop. | A16, W1 | Web, Page |
| WMSG-05 | Send a paste, a clipboard copy and a snapshot in parts. Hold back acknowledgements. Lose the connection between parts. Send session output and pings meanwhile. | At most 8 parts are unacknowledged. Other messages pass between parts. Text is cut between whole characters. Nothing of a run is used before its last part, and a lost run is never resumed. | W4, M19 | Web |
| WMSG-06 | Check the socket's extensions. | No compression is negotiated. | W11 | Web |
| WMSG-07 | Reach each close code, 4000 to 4007, and an unknown one. | The page does what the protocol's table says for each, with its agreed wording. An unknown code and a socket that ends without one are retried. | L3, L18, M12, W2 | Web, Page |

## The terminal

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WTERM-01 | Run the terminal fixtures of the monitor's specification in a session and show them in a web view: colours, wide and combined characters, the alternate screen, scroll regions, cursor shapes and a resize. | The cells, colours and cursor drawn in the page equal the expected ones, which were written by hand and are read from the page, not from xterm.js's own buffer. | B, LB | Page, all |
| WTERM-02 | Have a session write every kind of sequence that asks for something outside its grid, including control characters in their one-byte form, titles, links, clipboard writes, images, window operations and questions to the terminal. | None of it reaches the browser except permitted text and cell control. The web monitor sends no one-byte control and no operating-system command. Given such bytes directly, the page also swallows them: nothing opens, nothing is copied, no title changes and no reply is sent as input. | B | Web, Page |
| WTERM-03 | Give a session, a relay, a machine, a name, a note and a title text that looks like markup, script, style, an address, and text with direction-changing characters. Show it in every place the web view shows such text. | It is shown as those characters. Nothing runs, nothing becomes a link, and the order of the text beside it does not change. Where the layout cuts it, it ends with `…`. | BH, RL, AN40 | Page |
| WTERM-04 | Switch sessions, reconnect, resize and fall behind. Delay the painting of each restoration. Type throughout. | Every case is one `show` with a higher number, at exactly the stated size, after which nothing of the old content remains. After a switch or a reconnect, input made for an older restoration, or before the current one is wholly painted, is dropped and never reaches any session. Within one control period there are two exceptions. Keys typed while a resize restores the session again, or the daemon does because the web monitor fell behind its output ([ADR 0027](../../../adr/0027-a-client-that-falls-behind-is-restored-not-dropped.md), [#2548](https://github.com/jackgeek/climon2/issues/2548)), reach it, in order and once, when the new restoration is ready, as in the TUI monitor ([#1919](https://github.com/jackgeek/climon2/issues/1919), [#1937](https://github.com/jackgeek/climon2/issues/1937)). Keys typed on a painted picture while the web view is behind, and until its new one is painted, reach the session at once, in order and once. A key goes again only if the daemon rejected it, at most 64 KiB is kept, and mouse reports and pastes are not kept. | B, BH | Web, Page |
| WTERM-05 | Type, hold keys, use an input method, an emoji, dead keys and the on-screen keyboard's own corrections. Paste text with line ends and with bracketed paste on and off. Let the program capture the mouse. | The session receives the expected bytes, each once. The monitor library, not xterm.js, brackets a paste. Mouse reports follow the program's request, and a Shift drag selects instead. | B, MB, BH | Page, all |
| WTERM-06 | Paste 1 MiB of text and one byte over. Send input faster than the session takes it. | The first arrives whole. The second is refused in the page, naming the limit, before anything is sent. There is no limit on the rate of input. What cannot be taken is discarded and shown as rejected, never queued. | M22-23 | Web, Page |
| WTERM-07 | Scroll back while output arrives, by wheel and by one finger, in the normal and the alternate screen. Press `↓ Live`. Type. | The position stays on the same rows. The alternate screen never uncovers normal history. Typing returns to live and the key is sent. A history that was cut says so. | MB, BH | Page |
| WTERM-08 | Open the copy panel on a session with history. Select, copy, strip decorations, mark a rectangle by mouse and by touch, and press Refresh. Ask for a second snapshot while one runs, and one when the web monitor has no room. | The panel holds the screen and history as plain text from the monitor library, opened at the end. A rectangle copies those cells with trailing spaces removed. Refresh takes a new snapshot. It is at most `show_bytes`, one at a time, and refused with a reason when there is no room. | W5, LK37, AC4-5, MB | Web, Page |
| WTERM-09 | Make the space smaller than five columns or three rows, with the on-screen keyboard, a drawer and a small window. | The page says `Terminal too small`, keeps control and its commands, sends no input and no invalid size, and reports no viewing. | BH, AN11 | Page |
| WTERM-10 | Run Toggle snapshot mode in both layouts, with the header shown and hidden, over a session that writes without end and over a program that takes the mouse. Raise attention and an ordinary toast, announce a pairing and lose the web view connection meanwhile. Select and copy, and run Copy selection with and without text selected. Then, each from a fresh start, type a key for the session, run another command, switch, resize, end the session, lose its link, lose the session to another web view, and run the toggle again. | The page stays as it was, sidebar, header and toasts included, while the session runs on, and the session is not viewed. The mouse selects text anywhere on it and never reaches the program. The control text reads `Snapshot`, and with the header hidden a notice says that the mode is on. Attention still arrives and the bell still rings, while ordinary toasts wait for the mode to end. An announcement and the lost-connection bar show at once. Copy selection copies the selected text, or the whole picture with none selected, each row of the session as one line, and the mode stays on. Outside the mode, with no text selected, that command is unavailable with `No text selected`. Each act of the last list ends the mode, and the key then reaches the session and the command runs. No session content in the picture outlives a revocation or the 10 minutes of WLOSS-05. | TL, L6, D18 | Page |

## Choosing, holding and controlling a session

### The take control screen

The screen has the TUI's words. It says
`This session is being viewed elsewhere.` once another client or web view
took the session from this one, and otherwise
`This session is not controlled here.` The control text reads
`Not controlling`.

### Retained history

The history of a finished, disconnected or link-lost session can be read and
not typed into. A **banner** across the top of the history has the words of
the TUI's read-only history tab, and the control text reads `Read-only`:

| State | Banner |
|---|---|
| Succeeded | `Succeeded · read-only history` |
| Failed | `Failed (exit 2) · read-only history`, with the status label's own exit code or signal |
| Disconnected | `Disconnected · Reconnecting... · read-only history` |
| A relay's link lost | `Link lost · Reconnecting... · read-only history` |
| While that relay is dialled | `Dialling · Reconnecting... · read-only history` |
| Recovery stopped | `<label> · Not reconnecting: <why> · read-only history`, with the status label and the reason |
| Proven gone | `Session no longer exists` |

A live session that is scrolled back keeps the control text `History`.

### Scenarios

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WSEL-01 | For each deliberate act in the decision's table, target a session that is detached, controlled by `c2 attach`, controlled by a TUI monitor, and held by another web view. | The session is taken at once, with no second step. From another client it is a Take control and starts a control period. Between web views it starts none, and the size becomes the new holder's. The loser shows the take control screen with no session content. | H1-4, H8, BH | Web, Page |
| WSEL-02 | Give a window the focus, browse and highlight rows, close a panel, type at a take control screen, and have a deletion move the selection. | None of them takes a session, and no input goes to a session the user did not choose. | BH, L21 | Web, Page |
| WSEL-03 | Reload the page, open a second tab, open the page in another paired browser, hide the page and see it again, each also while a terminal has the session, and open the page when the remembered session has ended. | The page goes to the session that paired browser showed last, taking control of it with no question, whoever has it ([#2578](https://github.com/jackgeek/climon2/issues/2578)). A page that is seen again takes its own session so too. A session taken from a page that is there stays taken. With none it opens on the sessions list. Nothing of this is kept in the browser. | H5, BH | Web, Page |
| WSEL-04 | Lose the holder's connection for 14.999 seconds and for 15, on the test's clock, with and without another web view that has the session selected. Switch away on purpose. | Within the grace nothing changes and the web monitor sends no input. At 15 seconds the session goes to the web view that held it most recently and still has it selected. With none, the web monitor yields. A deliberate switch yields at once. | H7, PS10-11, Y1-2, Y8 | Web |
| WSEL-05 | Yield a session, then show it again by an automatic return: with nobody having controlled it, and after another client took and left it. Then choose it by hand. Have the stream of a session on another machine fall behind, with nobody taking the session meanwhile and with a client taking it. Use a daemon without the yield capability. | The automatic return retakes it only in the first case, and otherwise shows the take control screen. The same holds after the stream fell behind. The choice by hand always takes it. With the older daemon control is kept, with no automatic retake. | H6, PS12, Y6-7, Y10, BH | Web |
| WSEL-06 | Close every web view. Kill the web monitor outright while it holds a session, kept and ordinary. | The web monitor keeps its passive connections, holds no control and never exits for being idle. A yielded session runs on with no controller. A killed web monitor's sessions follow the monitor's existing rules. | PS6-8, PS14 | Web |
| WSEL-07 | Cover the session with each panel, glance at the sidebar, hide the tab, scroll back, and put a toast over the cells. Raise attention each time. | Control is kept in every case. The session counts as viewed only when the holder is visible, focused, live, painted and uncovered. The program is told about focus in that case only. Attention is acknowledged only by the acts the decision lists, once viewed, and never from the take control screen. | H10, H12, B, BH | Web, Page |
| WSEL-08 | Finish a session, and separately lose one, while three web views of different sizes have it selected. Scroll, copy and change the font in each. Reconnect the lost one. | All three read the [retained history](#retained-history) at once, each with its own position, under the banner for its state and with the control text `Read-only`. The way to its newest row says `↓ End`. None resizes or acquires it. On reconnection the history goes everywhere. Only the earlier holder may resume, and the others show the take control screen until the user chooses. | BH, TL6 | Web, Page |
| WSEL-09 | Press Take control on the take control screen while another client also takes it. | The last takeover wins. The button acts once, and input typed meanwhile goes nowhere. | H9, BH | Web, Page |
| WSEL-10 | Go through every state of the decision's table of monitor states, from starting to a page that cannot draw. | Each layout shows the agreed words and controls, those of the [take control screen](#the-take-control-screen) and of [retained history](#retained-history) included. A page that cannot draw says so and offers Reload without reloading itself, and neither the web monitor nor another web view is affected. The page offers no way to stop the web monitor. | BH, MB, TL6 | Page |
| WSEL-11 | Delete a running, a finished and a disconnected session from a list with several web views open. Change the session's state while the dialog is open. Lose the connection after confirming. | Cancel comes first. The offer names the session and what will happen, and a changed offer is refused. Nothing is sent twice. Each web view whose selection vanished moves to a neighbour without taking it. | BH, W10 | Web, Page |

## Clipboard copies

A session's clipboard copy stays in its session daemon until the user runs
**Copy session clipboard**. The daemon's, the link's and the TUI's sides of
these decisions are proven by
[Hold a session's clipboard copy in the session daemon and pull it on demand](https://github.com/jackgeek/climon2/issues/1273).

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WCLIP-01 | Have a session copy text twice with two web views open, then run the command in one. | Each copy toasts in every web view, the holder's included, with the session and size and never the text. No byte of a copy crosses to any browser before the command runs. Then only the web view that ran it receives the latest copy, and its clipboard holds exactly that text. Tapping the toast copies nothing. | CL6-8, CL14, CL24, H13, BH | Web, Page, all |
| WCLIP-02 | Connect a web view after a copy was made. Make a copy while a relay's link is down, then let it return. Make a copy larger than the session's own limit. | The late web view shows no toast and can fetch the copy. The copy made in the gap toasts on reconnection. The one that is too large says so with the limit, and the earlier copy can still be fetched. | CL4-6, CL12, CL16 | Web |
| WCLIP-03 | Change the copy while it is being fetched. | The old copy arrives whole, then the new one is announced. | CL10 | Web |
| WCLIP-04 | Fetch in one web view, then in another before the first ends. Run the command twice in one web view on one session, and on two sessions. | The later fetch abandons the earlier, which says so and writes nothing. A second run on the same session is served by the first. | CL13, CL26 | Web |
| WCLIP-05 | Set `monitor.limits.payload.clipboard_kib` and offer copies exactly at it and one byte over. Offer one that is not valid text. | The first arrives. The second is refused from its stated size, naming both sizes, with nothing fetched. The third is refused with `This copy is not text a browser can take` and never altered. The web monitor holds no bytes afterwards. | CL1, CL19, CL22, CL25 | Web |
| WCLIP-06 | Reach each ending in the decision's table: no copy, the session ended, unreachable, and lost part way. Delay the copy for over a second on the test's clock. | Each gives its own notice and writes nothing. After one second the page says `Fetching the copy…`. | CL16-17 | Web, Page |
| WCLIP-07 | Have the copy arrive long after the key press and after the tap. Have the browser refuse the write. Take the browser's clipboard function away. | The write starts inside the press or tap and ends with the whole copy. A refusal is reported without showing the text, and the page drops it. With no clipboard function the command is unavailable, with its reason, and nothing is fetched. | CL27 | Page, all |
| WCLIP-08 | Lose the web view connection before the command and during a fetch. | The command is unavailable while the connection is lost. The fetch ends, writes nothing and is not resumed. | CL28 | Web, Page |

## Losing the connection and coming back

Every time in this section is asserted on clocks the test moves: the web
monitor's and the page's.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WLOSS-01 | Stay connected with traffic, with none, and with pings answered by a page whose own timers do not run. Silence each side for 14.999 seconds and for 15. | The web monitor pings every 5 seconds. Each side gives the other up at 15 seconds of silence and not before. The page that answers pings is kept. The WebSocket's own pings are not used. | L11-13 | Contract, Web, Page |
| WLOSS-02 | Cut the connection with a session shown and panels open. | The bar appears at once over the whole page with the agreed words and the last update's time. The session is unchanged in size, read-only, and can be scrolled and copied. Lists, header and toasts are marked stale. The [banner](#retained-history) of a session that is itself reconnecting is something else and looks different. | L1-5, LK1-3, LK5, TL6 | Page |
| WLOSS-03 | During the loss type, tap the key row, paste and press action buttons. Have input in flight when the connection drops. Then reconnect. | None of it ever reaches a session, and nothing in flight is sent again. The bar flashes, the action buttons are disabled, and scrolling, copying an open snapshot, font size and closing panels still work. | L8-9, LK4 | Web, Page, all |
| WLOSS-04 | Write in the composer, then lose and regain the connection, also onto the take control screen. | The draft and the composer's history survive and can be edited meanwhile. Insert is disabled until the web view is connected and holds the session. | L10 | Page |
| WLOSS-05 | Keep the connection lost for 10 minutes less a second, then 10 minutes. Do it with a page whose clock jumps over the bound while it sleeps. | At the bound session content, the sessions list, toasts and titles are gone and only the state of the connection and the user's drafts remain. The sleeping page checks this before it shows anything. | L6, L10, L19 | Page |
| WLOSS-06 | Refuse every attempt and record when each is made. Let one connection last 14.999 seconds and another 15. Leave one attempt with no answer. | The first attempt is immediate. Then the delay doubles from 1 to 30 seconds, each within 20%, without end. It starts again only after 15 seconds connected. An attempt with no answer is given up at 10 seconds and counts as a failure. | L14, L16, M26 | Contract, Page |
| WLOSS-07 | While waiting, make the page visible, report the network back, and press Retry now. Do the first while the old socket still reads as open. | Each makes an attempt at once and starts the delays again, the open-looking socket included. | L15 | Page |
| WLOSS-08 | Make a page visible with a live socket, with a dead one that reads as open, and after 15 seconds of silence. Have the dead one report its close late. | The live one answers one ping and stays. The dead one is given up after 3 seconds, and the silent one at once. A late event of an abandoned socket changes nothing. | L13, L19-20 | Page, all |
| WLOSS-09 | Fail for 30 seconds with the network up, and with it down. | Only the first adds the sentence about tunnels and the Reload button. The page never reloads itself to recover. | L16-17 | Page |
| WLOSS-10 | Reconnect after the holder's session was left alone, and after another web view or client took it. Keep a desktop tab hidden. | The first resumes at the bottom with no selection of text. The others show the take control screen. Its user's return to the page takes the session, once. A hidden tab stays connected and keeps its session. | L7, L21-22 | Web, Page |
| WLOSS-11 | Upgrade the web monitor with a page showing a session, with one holding a draft, and with one whose annotations are unsaved. | The first reloads itself and has its session back, which it takes if its user sees the page and another has the session. Its one marker holds nothing but that it reloaded and the session's identifier, and is deleted when read. The others show `climon2 was upgraded. Reload to continue.` and keep the text. | L24-26 | Page |
| WLOSS-12 | Navigate away and back with the browser's Back button. Look at what the browser kept. | The page closed its socket and emptied itself on leaving. The return loads it afresh, which counts as opening it. The browser's storage holds only the key, and nothing of any session. | L23, F2, F11 | Page, all |
| WLOSS-13 | Withdraw a public address, stop the web monitor, and start it again. | The page says which happened, keeps retrying and returns by itself once it can. With the web monitor stopped a fresh load gets the browser's own error page. | L3, L27, L35 | Web, Page |
