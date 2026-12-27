# Page tests

The web monitor's page in real browsers: the Page layer of the
[web monitor acceptance criteria](../../../docs/for-humans/behaviour/web-monitor/acceptance.md).
Run them with `cargo xtask page-tests`.
[Development](../../../docs/for-humans/development.md#page-tests) says how, and
how to write one.

| File | What it holds |
|---|---|
| `tests/` | The tests. |
| `crashing/` | Tests that fail on purpose, most because their browser crashes. Only `tests/crashes.spec.ts` and `tests/kept.spec.ts` run them, with `crashing.config.ts`, and read what each failure says and leaves. |
| `failing.ts` | Runs one test of `crashing/` and gives its failure. |
| `harness.ts` | What each test gets: a web monitor of its own, both clocks, stopped, and the two checks at its end. |
| `blanket.ts` | The two checks that end every test: nothing the test used is where it may not be, and no request left the page for another address. |
| `crashes.ts` | Whether the browser or a page of it crashed, which the harness adds to the failure of a test. |
| `kept.ts` | What is kept of the web monitor of a test that failed: what it had printed, the connections at its port, whether the browser still draws each page, and how each page stood. |
| `standing.ts` | How each page of a test that failed stood: what the browser says of it, what its stopped clock and its terminal wait for, and whether frames still come. |
| `exchanged.ts` | What each page and its web monitor sent each other last, heard in every test for the record of a failure: how much of the session came, and how much of it the page drew. |
| `machine.ts` | What the harness does otherwise on Windows: the names, the environment and the way out of the runner's job. |
| `web-monitor.ts` | Starts and stops `c2 web`, moves its clock and reads its log and its file of paired browsers. |
| `terminal.ts` | A command of the test's climon2 home in a terminal, such as `c2 web pair`: the terminal of the Rust tests, run by the test tool `climon2-page-terminal`. |
| `plain-transport.ts` | A transport that supplies no HTTPS: the browser's proxy, which brings it to the web monitor at a public address over plain HTTP, where the page has no secure context. |
| `transport.ts` | The transport stand-in, run by the test tool `climon2-page-transport`: a public address over HTTPS for the test's web monitor, the browser's proxy to it, and one byte of a file changed on the way when a test asks. `carried()` gives the tests that use it. |
| `policy.ts` | The page's content security policy: what the browser refused a page, what the page reported of it, and what the web monitor recorded. |
| `impostor.ts` | The impostor stand-in, run by the test tool `climon2-page-impostor`: a hostile site at an address of its own, or a program at the web monitor's address while that one is stopped. |
| `pairing.ts` | A pairing as a user makes it, `pair`, which gives a test a browser that is paired and has signed in, and `another`, which gives it a second browser. |
| `paired.ts` | The paired browsers in Settings, and a pairing that a web view starts there. |
| `passkey-device.ts` | A passkey device for a test: Chromium's own simulated one, and a stand-in of the test's for all three browsers. No test touches a real one. |
| `clipboard.ts` | The device's clipboard for a test of Copy session clipboard: each write that the page begins is kept in the page and never reaches the clipboard of the computer the test runs on. And every message a page and its web monitor sent each other, to find a copy that crossed. |
| `composing.ts` | The composer: its parts, its words and the way to it. |
| `program.ts` | A program in a session of the test's climon2 home, which writes what the test gives it and keeps what is typed into it: a few lines of bash, and on Windows the test tool `climon2-page-session`. |
| `input-method.ts` | The browser events that an input method, a dead key, an on-screen keyboard and a paste bring, where a test cannot have the real one. |
| `drawn.ts` | What the page draws of a session: its cells and its cursor, read from the browser and never from xterm.js. |
| `shown.ts` | A paired browser that shows a session, and one clear screen of it at a time. |
| `supplied.ts` | Hostile text for every field that a session, a relay, a machine or another browser fills, and what the page made of it: where it stands, whether anything was made from it, and whether it keeps its direction to itself and says where it is cut. |
| `given.ts` | A page that is given a session's bytes directly, on a socket of the test's: bytes that the web monitor would never let pass. |
| `scrolling.ts` | The wheel and the fingers of a user who reads back in a session's history, and what the browser's own copy takes of a row. |
| `annotations.ts` | The annotations drawer: its parts, its edge and its colour picker, a page that a test feeds with sessions to annotate, and what that page asked to be saved. |
| `frames.ts` | What the page and the web monitor sent each other of a session. |
| `fed.ts` | A web view that a test feeds with what a web monitor would tell it. |
| `places.ts` | Every panel and state of the page, as walks that a test goes through, the devices to do so on, and how each dialog is opened. A ticket that adds a panel or a state adds it here. |
| `wider-text.ts` | The page with wider text than the computer's own system font gives it, the same on every computer. |
| `looks.ts` | Which parts and states of the page a test left out, and how one looks to who sees no colours. |
| `rules.ts` | What of a page breaks a rule of WCAG 2.2 AA, by the rules engine axe-core, and which controls have no name or role. |
| `heard.ts` | What the live regions of a page say, each once and with its urgency. |
| `push.ts` | The push service of a browser, as a test has it. |
| `memory.ts` | What a page still holds: all the text of its document, hidden or not, and in Chromium what the memory of its script holds after a garbage collection. |
| `room.ts` | The room that the page has for its session, the frame round it, and when a change of it has come to the page. |
| `resizing.ts` | That a session is given one new size for a change of its room, and none without one. |
| `full-screen.ts` | Full screen as each browser of Playwright's has it: the size of the screen, the browser's own way out, and what it answered where it refuses. |
| `phone.ts` | A phone, as far as Chromium can be one: a finger, a touch device, and the room that an on-screen keyboard leaves. |
| `widths.ts` | The characters that the page and the monitor library's model give another number of cells. |
| `playwright.config.ts` | The three browsers, which tests run in each, and the limits that end a hung test: the one place that names real time. |
| `windows.config.ts` | The Windows set: the tests with `@windows` in their title, in Chromium. `cargo xtask page-smoke` runs them against a Windows release zip. |
