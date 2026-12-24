import { expect, test } from "bun:test";
import { type Facts, header, strip } from "../src/header";
import type { Selection } from "../src/messages";
import { row } from "./row";

function selection(rest: Partial<Selection> = {}): Selection {
  const live = { session: "1", view: "live", control: "controlling" } as const;
  return { type: "selection", ...live, message: null, older_omitted: false, ...rest };
}

const NOTHING: Facts = { row: undefined, selection: undefined, back: false, mode: "direct", incomplete: null };

test("the header says what is selected, how it stands and how keys work", () => {
  expect(header(NOTHING)).toEqual({
    label: "No session selected",
    status: "",
    control: "",
    mode: "Direct",
    error: "",
  });
  const selected = row("1", { name: "api", title: "vim", status: "Failed (exit 3)" });
  expect(header({ ...NOTHING, row: selected, selection: selection(), mode: "prefixed" })).toEqual({
    label: "api • vim",
    status: "Failed (exit 3)",
    control: "Controlling",
    mode: "Prefixed",
    error: "",
  });
});

test("each control state has its words, and one that does not apply has none", () => {
  const words = {
    controlling: "Controlling",
    not_controlling: "Not controlling",
    acquiring: "Acquiring",
    restoring: "Restoring",
    history: "Read-only",
  };
  for (const [control, said] of Object.entries(words)) {
    expect(header({ ...NOTHING, selection: selection({ control }) }).control).toBe(said);
  }
  for (const control of [null, "later"]) {
    expect(header({ ...NOTHING, selection: selection({ control }) }).control).toBe("");
  }
});

test("a live session that is scrolled back says so in place of its control state", () => {
  const said = (rest: Partial<Selection>) =>
    header({ ...NOTHING, back: true, selection: selection(rest) }).control;
  expect(said({})).toBe("History");
  // What cannot be typed into says that it is read-only, wherever it is read.
  expect(said({ view: "history", control: "history" })).toBe("Read-only");
  expect(header({ ...NOTHING, back: true }).control).toBe("");
});

test("what is wrong with the session comes before what is wrong with the list", () => {
  const incomplete = "cannot read the sessions";
  const lost = selection({ message: "Connection lost" });
  expect(header({ ...NOTHING, selection: selection(), incomplete }).error).toBe(incomplete);
  expect(header({ ...NOTHING, selection: lost, incomplete }).error).toBe("Connection lost");
  expect(header({ ...NOTHING, selection: lost }).error).toBe("Connection lost");
});

test("WLIM-06: what is said in place of a session that is too large is not said in the header too", () => {
  const incomplete = "cannot read the sessions";
  const refused = selection({ view: "too_large", message: "too large" });
  expect(header({ ...NOTHING, selection: refused })).toMatchObject({ control: "Controlling", error: "" });
  expect(header({ ...NOTHING, selection: refused, incomplete }).error).toBe(incomplete);
});

test("WSEL-01: what the take control screen says is not said in the header as something wrong", () => {
  const incomplete = "cannot read the sessions";
  const taken = selection({
    view: "placeholder",
    control: "not_controlling",
    message: "This session is being viewed elsewhere.",
  });
  expect(header({ ...NOTHING, selection: taken })).toEqual({
    label: "No session selected",
    status: "",
    control: "Not controlling",
    mode: "Direct",
    error: "",
  });
  expect(header({ ...NOTHING, selection: taken, incomplete }).error).toBe(incomplete);
});

test("WSEL-08: history is read-only, and what its banner says is not said in the header too", () => {
  const incomplete = "cannot read the sessions";
  const kept = selection({ view: "history", control: "history", message: "Succeeded · read-only history" });
  // Scrolled back or not: only a live session's control text changes by it.
  for (const back of [false, true]) {
    expect(header({ ...NOTHING, selection: kept, back })).toMatchObject({ control: "Read-only", error: "" });
  }
  expect(header({ ...NOTHING, selection: kept, incomplete }).error).toBe(incomplete);
});

test("the strip says the same, but not that the web view controls the session", () => {
  const selected = row("1", { name: "api", title: "vim", status: "Idle" });
  const said = (rest: Partial<Facts>) => strip({ ...NOTHING, row: selected, selection: selection(), ...rest });
  expect(said({ incomplete: "late" })).toEqual({ label: "api • vim", status: "Idle", control: "" });
  expect(said({ back: true }).control).toBe("History");
  expect(said({ selection: selection({ control: "acquiring" }) }).control).toBe("Acquiring");
  expect(strip(NOTHING)).toEqual({ label: "No session selected", status: "", control: "" });
});
