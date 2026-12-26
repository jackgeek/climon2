// WSEL-10 of the web monitor acceptance documents, in the page's logic: when
// the page counts as one that cannot draw.
import { expect, test } from "bun:test";
import { Failing } from "../src/failing";

const SCRIPT = "https://c2.example/assets/main.js";
const own = { filename: SCRIPT, error: new Error("no such cell") };

function made() {
  let failed = 0;
  const failing = new Failing(SCRIPT, () => {
    failed += 1;
  });
  return { failing, failed: () => failed };
}

test("WSEL-10: an error that the page's script did not catch while it draws ends the drawing, once", () => {
  const { failing, failed } = made();
  failing.draws(true);
  failing.seen(own);
  expect(failed()).toBe(1);
  // What comes to pieces after it is not said again.
  failing.seen(own);
  failing.draws(true);
  failing.seen(own);
  expect(failed()).toBe(1);
});

test("a page that draws no web view does not fail, whatever is left of the last one", () => {
  const { failing, failed } = made();
  failing.seen(own);
  failing.draws(true);
  failing.draws(false);
  failing.seen(own);
  expect(failed()).toBe(0);
  failing.draws(true);
  failing.seen(own);
  expect(failed()).toBe(1);
});

test("what the browser reports with no error, and what another script throws, is not the page's", () => {
  const { failing, failed } = made();
  failing.draws(true);
  // "ResizeObserver loop completed with undelivered notifications."
  failing.seen({ filename: SCRIPT, error: null });
  failing.seen({ filename: SCRIPT, error: undefined });
  failing.seen({ filename: "chrome-extension://abc/content.js", error: new Error("theirs") });
  failing.seen({ filename: "", error: new Error("theirs") });
  expect(failed()).toBe(0);
});
