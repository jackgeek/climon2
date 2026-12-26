import { expect, test } from "bun:test";
import { type Facts, cue, fault, header, strip } from "../src/header";
import type { Selection } from "../src/messages";
import { row } from "./row";

function selection(rest: Partial<Selection> = {}): Selection {
  const live = { session: "1", view: "live", control: "controlling" } as const;
  return { type: "selection", ...live, message: null, older_omitted: false, ...rest };
}

const NOTHING: Facts = {
  row: undefined,
  selection: undefined,
  snapshot: false,
  back: false,
  mode: "direct",
  waits: false,
  incomplete: null,
  relays: [],
  unfollowed: false,
  hint: "",
};

/** What is wrong with a list for which the web monitor says `cannot read the sessions`. */
const LATE = "Discovery incomplete: cannot read the sessions";

/** The links slot of the header is drawn apart from its items, and the palette has no key that may be named. */
const NONE = { links: "", palette_hint: "" };

test("the header says what is selected, how it stands and how keys work", () => {
  expect(header(NOTHING)).toEqual({
    label: "No session selected",
    status: "",
    control: "",
    key_mode: "Direct",
    error: "",
    ...NONE,
  });
  const selected = row("1", { name: "api", title: "vim", status: "Failed (exit 3)" });
  expect(header({ ...NOTHING, row: selected, selection: selection(), mode: "prefixed" })).toEqual({
    label: "api • vim",
    status: "Failed (exit 3)",
    control: "Controlling",
    key_mode: "Prefixed",
    error: "",
    ...NONE,
  });
});

test("WTERM-10: in Snapshot mode the control text says so, in both layouts and whatever the session's state", () => {
  for (const facts of [{ selection: selection() }, { selection: selection(), back: true }, { selection: selection({ view: "history", control: "history" }) }, {}]) {
    const now = { ...NOTHING, ...facts, snapshot: true };
    expect([header(now).control, strip(now).control]).toEqual(["Snapshot", "Snapshot"]);
  }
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
  expect(header({ ...NOTHING, selection: selection(), incomplete }).error).toBe(LATE);
  expect(header({ ...NOTHING, selection: lost, incomplete }).error).toBe("Connection lost");
  expect(header({ ...NOTHING, selection: lost }).error).toBe("Connection lost");
});

test("WSEL-11: a Delete that ended no session is what is wrong with it, before all else", () => {
  const why = "Termination refused: busy";
  const failed = row("1", { delete_error: why });
  const lost = selection({ message: "Connection lost" });
  expect(header({ ...NOTHING, row: failed, selection: lost, incomplete: "cannot read" }).error).toBe(why);
  const placeholder = selection({ view: "placeholder", message: "elsewhere" });
  expect(header({ ...NOTHING, row: failed, selection: placeholder }).error).toBe(why);
  expect(header({ ...NOTHING, row: row("1"), selection: lost }).error).toBe("Connection lost");
});

test("WLIM-06: what is said in place of a session that is too large is not said in the header too", () => {
  const incomplete = "cannot read the sessions";
  const refused = selection({ view: "too_large", message: "too large" });
  expect(header({ ...NOTHING, selection: refused })).toMatchObject({ control: "Controlling", error: "" });
  expect(header({ ...NOTHING, selection: refused, incomplete }).error).toBe(LATE);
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
    key_mode: "Direct",
    error: "",
    ...NONE,
  });
  expect(header({ ...NOTHING, selection: taken, incomplete }).error).toBe(LATE);
});

test("WSEL-08: history is read-only, and what its banner says is not said in the header too", () => {
  const incomplete = "cannot read the sessions";
  const kept = selection({ view: "history", control: "history", message: "Succeeded · read-only history" });
  // Scrolled back or not: only a live session's control text changes by it.
  for (const back of [false, true]) {
    expect(header({ ...NOTHING, selection: kept, back })).toMatchObject({ control: "Read-only", error: "" });
  }
  expect(header({ ...NOTHING, selection: kept, incomplete }).error).toBe(LATE);
});

test("WSEL-10: with nothing to draw the header says what is selected, and what stands in its place is said there alone", () => {
  const incomplete = "cannot read the sessions";
  const none = selection({ session: null, view: "none", control: null });
  expect(header({ ...NOTHING, selection: none, incomplete })).toEqual({
    label: "No session selected",
    status: "",
    control: "",
    key_mode: "Direct",
    error: "",
    ...NONE,
  });
  const selected = row("1", { title: "vim", status: "Unavailable" });
  const empty = selection({ view: "empty", control: null, message: "Unavailable" });
  expect(header({ ...NOTHING, row: selected, selection: empty })).toMatchObject({
    label: "vim",
    status: "Unavailable",
    control: "",
    error: "",
  });
  // The place of a session says nothing of the list.
  expect(header({ ...NOTHING, selection: empty, incomplete }).error).toBe(LATE);
});

test("the strip says the same, but not that the web view controls the session", () => {
  const selected = row("1", { name: "api", title: "vim", status: "Idle" });
  const facts: Facts = { ...NOTHING, row: selected, selection: selection(), incomplete: "late" };
  expect(strip(facts)).toEqual({ ...header(facts), control: "" });
  const said = (rest: Partial<Facts>) => strip({ ...facts, ...rest }).control;
  expect(said({ back: true })).toBe("History");
  expect(said({ selection: selection({ control: "acquiring" }) })).toBe("Acquiring");
  expect(strip(NOTHING)).toEqual(header(NOTHING));
});

test("the strip has the mark of the relays whose links are down, and the header's items have none", () => {
  const relays = [
    { relay: "aa", name: "yak", down: true },
    { relay: "bb", name: "laptop", down: false },
  ];
  expect(strip({ ...NOTHING, relays }).links).toBe("○ 1");
  expect(header({ ...NOTHING, relays }).links).toBe("");
  expect(strip({ ...NOTHING, relays: relays.slice(1) }).links).toBe("");
  expect(strip({ ...NOTHING, relays: relays.slice(1), unfollowed: true }).links).toBe("○ 0");
});

test("#2211: what is wrong with a session is told of its own row", () => {
  const lost: Selection = { ...selection(), session: "1", message: "Connection lost" };
  expect(fault(row("1"), lost)).toBe("Connection lost");
  expect(fault(row("2"), lost)).toBeNull();
  expect(fault(row("1"), undefined)).toBeNull();
  expect(fault(row("1"), { ...lost, message: null })).toBeNull();
  // What stands in the session's place says it there.
  expect(fault(row("1"), { ...lost, view: "history" })).toBeNull();
  const failed = { delete_error: "Termination refused" };
  expect(fault(row("1", failed), lost)).toBe("Termination refused");
  expect(fault(row("2", failed), lost)).toBe("Termination refused");
});

test("while a prefix waits the cue stands in the place of the key mode, in both modes (KEY-15)", () => {
  expect(cue({ mode: "direct", waits: false })).toBe("");
  for (const [mode, says] of [
    ["direct", "Direct · prefix…"],
    ["prefixed", "Prefixed · prefix…"],
  ] as const) {
    const facts = { ...NOTHING, mode, waits: true };
    expect([cue(facts), header(facts).key_mode, strip(facts).key_mode]).toEqual([says, "", ""]);
  }
});

test("the hint of the palette is said in either row", () => {
  const facts = { ...NOTHING, hint: "Ctrl+P: Commands" };
  expect([header(facts).palette_hint, strip(facts).palette_hint]).toEqual(["Ctrl+P: Commands", "Ctrl+P: Commands"]);
});
