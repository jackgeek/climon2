# Page tests

The web monitor's page in real browsers: the Page layer of the
[web monitor acceptance criteria](../../../docs/for-humans/behaviour/web-monitor/acceptance.md).
Run them with `cargo xtask page-tests`.
[Development](../../../docs/for-humans/development.md#page-tests) says how, and
how to write one.

| File | What it holds |
|---|---|
| `tests/` | The tests. |
| `harness.ts` | What each test gets: a web monitor of its own, both clocks, stopped, and the two checks at its end. |
| `blanket.ts` | The two checks that end every test: nothing the test used is where it may not be, and no request left the page for another address. |
| `web-monitor.ts` | Starts and stops `c2 web`, moves its clock and reads its log. |
| `playwright.config.ts` | The three browsers, which tests run in each, and the limits that end a hung test: the one place that names real time. |
