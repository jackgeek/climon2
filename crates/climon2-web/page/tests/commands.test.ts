// What each command of the web view says of itself: whether it can run, on
// which session, and by which keys. The commands are those of the case file
// that the monitor library generates, which is a link here.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { type Aim, type Command, type Now, commands, hint, listed, spelled, stands, unable } from "../src/commands";

type Named = Pick<Command, "id" | "name" | "session">;
const file: { commands: Named[] } = JSON.parse(readFileSync(`${import.meta.dir}/key-and-search-cases.json`, "utf8"));
const TOLD = file.commands.map((command): Command => ({ ...command, scope: "everywhere", keys: [] }));
const ALL = commands({ commands: TOLD });

const command = (id: string) => ALL.find((command) => command.id === id) as Command;

/** `one` is selected and `two` is there too. All can be done. */
const NOW: Now = {
  told: new Map(),
  selected: "one",
  listed: (session) => session === "one" || session === "two",
  wide: true,
  enlarges: () => true,
  editing: false,
  lost: false,
  clipboard: true,
  marked: true,
  snapshot: false,
};
const HERE: Aim = { target: "one", selected: "one" };
const why = (id: string, now: Partial<Now> = {}, aim: Partial<Aim> = {}) =>
  unable(command(id), { ...HERE, ...aim }, { ...NOW, ...now });

test("the web view's own commands come after the library's, and have no key", () => {
  expect(ALL.slice(0, TOLD.length)).toEqual(TOLD);
  expect(ALL.slice(TOLD.length)).toEqual(
    [
      ["web.compose", "Compose"],
      ["web.copy", "Select and copy"],
      ["web.font_smaller", "Smaller font"],
      ["web.font_larger", "Larger font"],
      ["web.screen_reader", "Toggle screen reader mode"],
      ["web.settings", "Settings"],
    ].map(([id, name]) => ({ id, name, session: null, scope: "everywhere", keys: [] })),
  );
  expect(commands(undefined)).toEqual(ALL.slice(TOLD.length));
});

test("every command can run where all can be done", () => {
  expect(ALL.filter(({ id }) => why(id, { editing: true }) !== undefined)).toEqual([]);
});

test("WLINK-06: no relay command is unavailable for the links dialog being closed, and each can still be for what the web monitor says", () => {
  const relays = ["links.pair", "links.edit", "links.disconnect", "links.reconnect", "links.forget"];
  expect(relays.map((id) => why(id))).toEqual(relays.map(() => undefined));
  expect(why("links.open")).toBeUndefined();
  expect(why("links.edit", { told: new Map([["links.edit", "Links are off"]]) })).toBe("Links are off");
});

test("WLINK-06: the palette names a relay command's key with where it acts, and every other key as it is pressed", () => {
  expect(listed(bound("links.pair", ["P"], "links_dialog"), "direct", "Ctrl+5")).toEqual(["P in the dialog"]);
  expect(listed(bound("links.forget", ["Delete", "Ctrl+K"], "links_dialog"), "prefixed", "Ctrl+5")).toEqual(["Delete in the dialog", "Ctrl+K in the dialog"]);
  expect(listed(bound("links.edit", [], "links_dialog"), "direct", "Ctrl+5")).toEqual([]);
  expect(listed(bound("links.open", ["Ctrl+L"]), "direct", "Ctrl+5")).toEqual(["Ctrl+L"]);
  expect(listed(bound("session.take_control", ["T"], "placeholder"), "prefixed", "Ctrl+5")).toEqual(["T"]);
  expect(listed(bound("session.revert_field", ["Ctrl+R"], "annotations_editor"), "prefixed", "Ctrl+5")).toEqual(["Ctrl+R"]);
  expect(listed(bound("session.send_prefix", ["F2"]), "direct", "Ctrl+5")).toEqual(["Ctrl+5 then Ctrl+5", "Ctrl+5 then F2"]);
});

test("WTOAST-04, TST-07: Toggle bell says after its name whether the bell is on, and no other command says anything", () => {
  expect(command("bell.toggle").name).toBe("Toggle bell");
  expect([true, false].map((on) => stands(command("bell.toggle"), on))).toEqual([" (on)", " (off)"]);
  const others = ALL.filter(({ id }) => id !== "bell.toggle");
  expect(new Set(others.map((one) => stands(one, true)))).toEqual(new Set([""]));
});

test("WCLIP-07, WCLIP-08: Copy session clipboard cannot run without a clipboard function, nor while the connection is lost", () => {
  expect(why("clipboard.copy")).toBeUndefined();
  expect(why("clipboard.copy", {}, { target: "two" })).toBeUndefined();
  expect(why("clipboard.copy", { clipboard: false })).toBe("This browser has no clipboard function");
  expect(why("clipboard.copy", { lost: true })).toBe("Not connected");
  // What never changes is said first.
  expect(why("clipboard.copy", { lost: true, clipboard: false })).toBe("This browser has no clipboard function");
  // Else it is the web monitor's to say, and the session's.
  const told = new Map([["clipboard.copy", "No session selected"]]);
  expect(why("clipboard.copy", { told, selected: null }, { target: null, selected: null })).toBe("No session selected");
  expect(why("clipboard.copy", {}, { target: "gone" })).toBe("No session selected");
  expect(why("clipboard.copy", { told, lost: true })).toBe("Not connected");
  // No other command is judged by either.
  expect(why("session.delete", { lost: true, clipboard: false })).toBeUndefined();
});

test("WTERM-10: Copy selection can run with text selected or in Snapshot mode, whatever the web monitor says", () => {
  const told = new Map([["selection.copy", "No text selected"], ["session.snapshot", "No session selected"]]);
  for (const now of [{ marked: true }, { snapshot: true }, { marked: true, snapshot: true, lost: true }]) {
    expect(why("selection.copy", { marked: false, ...now, told })).toBeUndefined();
  }
  expect(why("selection.copy", { marked: false })).toBe("No text selected");
  // What never changes is said first.
  for (const marked of [true, false]) {
    expect(why("selection.copy", { marked, snapshot: marked, clipboard: false })).toBe("This browser has no clipboard function");
  }
  for (const snapshot of [true, false]) {
    expect(why("session.snapshot", { told, snapshot, marked: false, clipboard: false, lost: true, selected: null })).toBeUndefined();
  }
});

test("a command that the web monitor says cannot run gives its reason", () => {
  const told = new Map([
    ["exit", "Close the page to leave"],
    ["session.delete", "This session is still starting"],
    ["session.send_key", "No session selected"],
  ]);
  expect(why("exit", { told })).toBe("Close the page to leave");
  expect(why("session.delete", { told })).toBe("This session is still starting");
  expect(why("session.send_key", { told })).toBe("No session selected");
  expect(why("sessions.next", { told })).toBeUndefined();
  // What is said of no session at all is said of the selected one, which is none.
  expect(why("session.delete", { told, selected: null }, { target: null, selected: null })).toBe("This session is still starting");
  // One of the page's own judgement gives way to nothing that was told.
  expect(why("exit", { told }, { target: "two", selected: "two" })).toBe("Close the page to leave");
});

test("a command acts on its own session or not at all", () => {
  const told = new Map([["session.delete", "Not this one"]]);
  // What is told is of the selected session, and not of a row that is highlighted.
  expect(why("session.delete", { told }, { target: "two" })).toBeUndefined();
  // Another one was selected meanwhile.
  expect(why("session.delete", { told, selected: "two" })).toBeUndefined();
  // Its session is gone, or there was none.
  const gone = "No session selected";
  expect(why("session.delete", { selected: "two", listed: (session) => session === "two" })).toBe(gone);
  expect(why("session.delete", {}, { target: null })).toBe(gone);
});

test("a key is sent to the session that was selected and to no other", () => {
  for (const id of ["session.send_key", "session.send_prefix"]) {
    expect(why(id, {}, { target: "two" })).toBeUndefined();
    expect(why(id, { selected: "two" })).toBe("No session selected");
  }
});

test("control is taken on the take control screen, which only the selected session has", () => {
  expect(why("session.take_control")).toBeUndefined();
  expect(why("session.take_control", {}, { target: "two" })).toBe("Only on the take control screen");
});

test("Revert field runs while the annotations drawer has the keyboard, whatever the web monitor says of it", () => {
  const told = new Map([["session.revert_field", "Told"]]);
  const only = "Only in the annotations editor";
  expect([why("session.revert_field"), why("session.revert_field", { told })]).toEqual([only, only]);
  expect(why("session.revert_field", { told, editing: true, wide: false }, { target: null })).toBeUndefined();
  // Another one says why it cannot run, there too.
  expect(why("session.note", { told: new Map([["session.note", "Told"]]), editing: true })).toBe("Told");
});

test("the drawers are the wide layout's, and the text has a smallest and a largest size", () => {
  for (const id of ["drawers.toggle", "sessions.collapse"]) {
    expect([why(id), why(id, { wide: false })]).toEqual([undefined, "Only in the wide layout"]);
  }
  // The annotations are edited in both.
  for (const id of ["session.annotations", "session.rename", "session.colour", "session.note"]) {
    expect([why(id), why(id, { wide: false })]).toEqual([undefined, undefined]);
  }
  const larger = { enlarges: (by: number) => by === 1 };
  const smaller = { enlarges: (by: number) => by === -1 };
  expect([why("web.font_smaller", larger), why("web.font_smaller", smaller)]).toEqual(["This is the smallest size", undefined]);
  expect([why("web.font_larger", smaller), why("web.font_larger", larger)]).toEqual(["This is the largest size", undefined]);
});

/** The command `id` with `keys`, which act in `scope`. */
function bound(id: string, keys: string[], scope: Command["scope"] = "everywhere", source: "default" | "fixed" = "default"): Command {
  return { ...command(id), scope, keys: keys.map((key) => ({ key, source, warnings: [] })) };
}

test("a key is named as it is pressed in the mode", () => {
  const palette = bound("palette", ["Ctrl+P", "P"]);
  expect(spelled(palette, "direct", "Ctrl+5")).toEqual(["Ctrl+P", "Ctrl+5 then P"]);
  expect(spelled(palette, "prefixed", "Ctrl+B")).toEqual(["Ctrl+B then Ctrl+P", "Ctrl+B then P"]);
  expect(spelled(bound("session.take_control", ["T"], "placeholder"), "prefixed", "Ctrl+5")).toEqual(["T"]);
  expect(spelled(bound("focus.next", ["Tab"], "everywhere", "fixed"), "direct", "Ctrl+5")).toEqual(["Ctrl+5 then Tab (fixed)"]);
  expect(spelled(bound("session.send_prefix", ["F2"]), "direct", "Ctrl+5")).toEqual(["Ctrl+5 then Ctrl+5", "Ctrl+5 then F2"]);
});

test("the hint names the first key of the palette, if it has one", () => {
  const told = (...commands: Command[]) => ({ prefix: "Ctrl+5", commands });
  const exit = bound("exit", ["X"]);
  expect(hint(told(exit, bound("palette", ["Ctrl+P", "P"])), "direct")).toBe("Ctrl+P: Commands");
  expect(hint(told(bound("palette", ["Ctrl+P"])), "prefixed")).toBe("Ctrl+5 then Ctrl+P: Commands");
  expect([hint(told(bound("palette", [])), "direct"), hint(told(exit), "direct"), hint(undefined, "direct")]).toEqual(["", "", ""]);
});
