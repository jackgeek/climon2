# Page tests

The web monitor's page in real browsers: the Page layer of the
[web monitor acceptance criteria](../../../docs/for-humans/behaviour/web-monitor/acceptance.md).
Run them with `cargo xtask page-tests`.
[Development](../../../docs/for-humans/development.md#page-tests) says how, and
how to write one.

| File | What it holds |
|---|---|
| `tests/` | The tests. |
| `harness.ts` | What each test gets: a web monitor of its own, and both clocks, stopped. |
| `web-monitor.ts` | Starts and stops `c2 web`, moves its clock and reads its log. |
| `give-up.ts` | The one place that touches real time: it ends a hung test. |
| `playwright.config.ts` | The three browsers, and which tests run in each. |
