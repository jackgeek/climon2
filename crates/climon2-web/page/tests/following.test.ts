// WACC-05 of the web monitor acceptance documents in the page's logic: what
// a screen reader is told of the session as it changes (resolution #1141,
// items 24 and 25), and that it is told each once.
import { expect, test } from "bun:test";
import { Following, PREFIX } from "../src/following";
import type { Selection } from "../src/messages";
import { row } from "./row";

const ROWS = [row("1", { name: "api", title: "vim" }), row("2", { title: "build", machine: "desk" }), row("3", { title: "logs" })];

function selection(session: string | null, control: string | null = "controlling", view: Selection["view"] = "live"): Selection {
  return { type: "selection", session, view, control, message: null, older_omitted: false };
}

/** Follows a web view, and gives what is said of each thing that it is told. */
function following() {
  const said: string[] = [];
  const mine = new Following((text) => void said.push(text));
  return (now: Partial<Parameters<Following["follows"]>[0]>, waits = false) => {
    mine.follows({ rows: ROWS, selection: undefined, back: false, ...now }, waits);
    return said.splice(0);
  };
}

test("wacc_05: a session is named as it comes to be shown, and not again", () => {
  const follows = following();
  expect(follows({})).toEqual([]);
  expect(follows({ selection: selection("1") })).toEqual(["api • vim"]);
  expect(follows({ selection: selection("1") })).toEqual([]);
  // Its machine is on a line of its own.
  expect(follows({ selection: selection("2") })).toEqual(["build\ndesk"]);
  // What it is called now is news of the program's, and is not said.
  expect(follows({ rows: [row("2", { title: "tests" })], selection: selection("2") })).toEqual([]);
  expect(follows({ selection: selection("1") })).toEqual(["api • vim"]);
  // With none shown nothing is said, and the next one is named, also when it is the same.
  expect(follows({ selection: selection(null, null, "none") })).toEqual([]);
  expect(follows({ selection: selection("1") })).toEqual(["api • vim"]);
});

test("wacc_05: a session whose row is not told yet is named once it is", () => {
  const follows = following();
  expect(follows({ rows: undefined, selection: selection("1", "not_controlling") })).toEqual([]);
  expect(follows({ rows: [], selection: selection("1", "not_controlling") })).toEqual([]);
  expect(follows({ selection: selection("1", "not_controlling") })).toEqual(["api • vim", "Not controlling"]);
});

test("wacc_05: a change of control is said once it lasts, and only where it is not as the user takes it to be", () => {
  const follows = following();
  follows({ selection: selection("1", "acquiring") });
  for (const control of ["controlling", "restoring", "acquiring", "controlling"]) {
    expect(follows({ selection: selection("1", control) })).toEqual([]);
  }
  expect(follows({ selection: selection("1", "not_controlling", "placeholder") })).toEqual(["Not controlling"]);
  expect(follows({ selection: selection("1", "not_controlling", "placeholder") })).toEqual([]);
  expect(follows({ selection: selection("1", "acquiring") })).toEqual([]);
  expect(follows({ selection: selection("1") })).toEqual(["Controlling"]);
  // The next session is taken to be controlled again.
  follows({ selection: selection("1", "not_controlling") });
  expect(follows({ selection: selection("3") })).toEqual(["logs"]);
});

test("wacc_05: that the user reads back in the history is said, and that they are back", () => {
  const follows = following();
  follows({ selection: selection("1") });
  expect(follows({ selection: selection("1"), back: true })).toEqual(["History"]);
  expect(follows({ selection: selection("1"), back: true })).toEqual([]);
  expect(follows({ selection: selection("1") })).toEqual(["Controlling"]);
  // The banner over what is left of a session says so.
  expect(follows({ selection: selection("1", "history", "history"), back: true })).toEqual([]);
});

test("wacc_05: a prefix that waits is said as it begins to", () => {
  const follows = following();
  expect(follows({}, true)).toEqual(["Prefix. Waiting for its key"]);
  expect(follows({}, true)).toEqual([]);
  expect(follows({})).toEqual([]);
  expect(follows({}, true)).toEqual([PREFIX]);
});
