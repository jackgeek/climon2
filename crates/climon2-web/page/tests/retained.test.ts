// WSEL-08 of the web monitor acceptance documents, in the page's logic: what
// the page says over a session's history, and how the keyboard moves the
// user in it. Each expectation is written from that row and from the web
// view protocol's page of `selection`.
import { expect, test } from "bun:test";
import type { Selection } from "../src/messages";
import { banner, latest, moved } from "../src/retained";

function selection(view: Selection["view"], message: string | null): Selection {
  return { type: "selection", session: "a", view, control: null, message, older_omitted: false };
}

test("the banner has the web monitor's words, over history alone", () => {
  const words = "Failed (exit 2) · read-only history";
  expect(banner(selection("history", words))).toBe(words);
  expect(banner(selection("history", null))).toBe("");
  for (const view of ["live", "placeholder", "too_large", "empty", "none"] as const) {
    expect(banner(selection(view, words))).toBe("");
  }
  expect(banner(undefined)).toBe("");
});

test("#2211: the way to the newest row says Live over a live session, and End over what was kept", () => {
  expect(latest(selection("history", null))).toBe("↓ End");
  for (const view of ["live", "placeholder", "too_large", "empty", "none"] as const) {
    expect(latest(selection(view, null))).toBe("↓ Live");
  }
});

/** What the key `key` does where 10 rows of 250 show, with `held` keys held. */
function press(key: string, held: Partial<KeyboardEvent> = {}, page = 10) {
  const event = { key, ctrlKey: false, metaKey: false, altKey: false, ...held };
  return moved(event, { page, all: 250 });
}

test("the arrow and page keys, Home and End move the user", () => {
  expect(press("ArrowUp")).toEqual({ rows: -1, columns: 0 });
  expect(press("ArrowDown")).toEqual({ rows: 1, columns: 0 });
  expect(press("ArrowLeft")).toEqual({ rows: 0, columns: -8 });
  expect(press("ArrowRight")).toEqual({ rows: 0, columns: 8 });
  // A row of the page before stays in sight.
  expect(press("PageUp")).toEqual({ rows: -9, columns: 0 });
  expect(press("PageDown")).toEqual({ rows: 9, columns: 0 });
  expect(press("Home")).toEqual({ rows: -250, columns: 0 });
  expect(press("End")).toEqual({ rows: 250, columns: 0 });
});

test("a page key moves a row at least", () => {
  for (const page of [0, 1, 2]) {
    expect(press("PageDown", {}, page)).toEqual({ rows: 1, columns: 0 });
  }
  expect(press("PageDown", {}, 3)).toEqual({ rows: 2, columns: 0 });
});

test("any other key is left to the browser", () => {
  for (const key of ["a", "Enter", "Tab", "Escape", " "]) {
    expect(press(key)).toBeUndefined();
  }
  for (const held of ["ctrlKey", "metaKey", "altKey"]) {
    expect(press("ArrowUp", { [held]: true })).toBeUndefined();
  }
});
