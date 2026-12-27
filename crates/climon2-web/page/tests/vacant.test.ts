// WSEL-10 of the web monitor acceptance documents, in the page's logic: the
// words in the place of a session when there is none to draw. Each
// expectation is written from resolution #1137, "Monitor states and exit",
// and from the terminal monitor's strings (climon2-monitor's README,
// "On-screen strings").
import { expect, test } from "bun:test";
import type { Selection } from "../src/messages";
import { type Known, unlisted, vacant } from "../src/vacant";
import { row } from "./row";

const NONE: Selection = {
  type: "selection",
  session: null,
  view: "none",
  control: null,
  message: null,
  older_omitted: false,
};
const EMPTY: Selection = { ...NONE, session: "1", view: "empty", message: "Unavailable" };
const WHY = "the pass deadline passed";

function known(rest: Partial<Known> = {}): Known {
  return { selection: NONE, rows: [], starting: null, incomplete: null, small: false, ...rest };
}

test("WSEL-10: with no session selected it says whether there are any to select", () => {
  expect(vacant(known())).toEqual(["No sessions to show."]);
  expect(vacant(known({ rows: [row("1")] }))).toEqual(["No session selected."]);
});

test("WSEL-10: while the monitor starts it says how far that is, whatever is listed", () => {
  const said = (total: number, ready: number, rows = [row("1")]) =>
    vacant(known({ starting: { total, ready }, rows }));
  expect(said(3, 1)).toEqual(["Connecting to 3 sessions (1 ready)"]);
  expect(said(2, 0, [])).toEqual(["Connecting to 2 sessions (0 ready)"]);
  expect(said(1, 0)).toEqual(["Connecting to 1 session (0 ready)"]);
  expect(said(0, 0)).toEqual(["Connecting to 0 sessions (0 ready)"]);
});

test("WSEL-10: a list that may lack sessions is never said to be whole", () => {
  const late = `Discovery incomplete: ${WHY}`;
  expect(vacant(known({ incomplete: WHY }))).toEqual(["No sessions to show.", late]);
  expect(vacant(known({ incomplete: WHY, starting: { total: 2, ready: 1 } }))).toEqual([
    "Connecting to 2 sessions (1 ready)",
    late,
  ]);
});

test("WSEL-10: a session with no content says so, and how it stands", () => {
  const none = "No terminal content is available.";
  // What the list lacks has nothing to do with it.
  const others = { rows: [row("1")], starting: { total: 2, ready: 1 }, incomplete: WHY };
  expect(vacant(known({ selection: EMPTY, ...others }))).toEqual([none, "Unavailable"]);
  expect(vacant(known({ selection: { ...EMPTY, message: null } }))).toEqual([none]);
});

test("nothing is said where something else stands, nor before the page was told", () => {
  for (const view of ["live", "history", "placeholder", "too_large"] as const) {
    expect(vacant(known({ selection: { ...EMPTY, view }, incomplete: WHY }))).toEqual([]);
  }
  expect(vacant(known({ selection: undefined }))).toEqual([]);
  expect(vacant(known({ rows: undefined }))).toEqual([]);
});

test("WTERM-09: with too little room it says that and nothing else, whatever stands there", () => {
  for (const view of ["none", "live", "history", "placeholder", "empty", "too_large"] as const) {
    const told = known({ selection: { ...EMPTY, view }, incomplete: WHY, small: true });
    expect(vacant(told), view).toEqual(["Terminal too small"]);
  }
  expect(vacant(known({ selection: undefined, rows: undefined, small: true }))).toEqual(["Terminal too small"]);
});

test("WSEL-10: the sessions list says what it lacks, for it may cover the session's place", () => {
  expect(unlisted(known())).toBe("No sessions to show.");
  expect(unlisted(known({ rows: [row("1")] }))).toBe("");
  expect(unlisted(known({ rows: undefined }))).toBe("");
  const starting = { total: 2, ready: 1 };
  expect(unlisted(known({ rows: [row("1")], starting }))).toBe("Connecting to 2 sessions (1 ready)");
  expect(unlisted(known({ rows: [row("1")], incomplete: WHY }))).toBe(`Discovery incomplete: ${WHY}`);
  // The reason is another party's: in this sentence it loses what changes the direction of writing.
  expect(unlisted(known({ rows: [row("1")], incomplete: "no\u202e \u2067list\u200f" }))).toBe("Discovery incomplete: no list");
  expect(unlisted(known({ incomplete: WHY }))).toBe(
    `No sessions to show. Discovery incomplete: ${WHY}`,
  );
});
