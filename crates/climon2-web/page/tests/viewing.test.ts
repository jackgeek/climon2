// WSEL-07 of the web monitor acceptance documents, in the page's logic: how
// much of its session the page says that it shows, and which session its
// user comes back to. Each expectation is written from resolution #1137.
import { expect, test } from "bun:test";
import type { Selection } from "../src/messages";
import { presence, returned, watched } from "../src/viewing";

test("WSEL-07: a session is viewed with nothing before it, covered by a panel, and glanced at otherwise", () => {
  const none = { snapshot: false, panel: false, sidebar: false, annotations: false, over: false };
  expect(presence(none)).toBe("viewed");
  expect(presence({ ...none, sidebar: true })).toBe("glanced");
  expect(presence({ ...none, annotations: true })).toBe("glanced");
  expect(presence({ ...none, over: true })).toBe("glanced");
  expect(presence({ ...none, sidebar: true, over: true })).toBe("glanced");
  for (const [sidebar, over] of [[false, false], [true, false], [false, true], [true, true]]) {
    expect(presence({ ...none, panel: true, sidebar, annotations: over, over })).toBe("covered");
  }
  // WTERM-10: a picture of the session is not the session.
  expect(presence({ ...none, snapshot: true })).toBe("covered");
});

const live: Selection = {
  type: "selection",
  session: "b/a",
  view: "live",
  control: "controlling",
  message: null,
  older_omitted: false,
};

test("WSEL-07: the user comes back to a live session alone", () => {
  expect(returned(live)).toBe("b/a");
  for (const view of ["none", "history", "placeholder", "empty", "too_large"] as const) {
    expect(returned({ ...live, view })).toBeUndefined();
  }
  expect(returned({ ...live, session: null })).toBeUndefined();
  expect(returned(undefined)).toBeUndefined();
});

test("a session is watched while it is live, on a connected page that can be seen", () => {
  const connected = { selection: live, lost: false };
  expect(watched(connected, true)).toBe(true);
  expect(watched(connected, false)).toBe(false);
  expect(watched({ ...connected, lost: true }, true)).toBe(false);
  for (const view of ["none", "history", "placeholder", "empty", "too_large"] as const) {
    expect(watched({ ...connected, selection: { ...live, view } }, true)).toBe(false);
  }
  expect(watched({ ...connected, selection: undefined }, true)).toBe(false);
});
