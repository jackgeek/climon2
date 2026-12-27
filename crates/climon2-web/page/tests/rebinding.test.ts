// WKEY-03 and WKEY-04 of the web monitor acceptance documents, in the page:
// what the key bindings screen asks, sends and says. The words are the TUI's
// (docs/tui/keyboard.md, "Key bindings screen").
import { expect, test } from "bun:test";
import { type Bindable, type Change, Rebinding, details, unchangeable } from "../src/rebinding";

const command = (id: string, name: string, keys: string[], rest: Partial<Bindable> = {}): Bindable => ({
  id,
  name,
  group: "Monitor",
  session: null,
  scope: "everywhere",
  source: "default",
  ignored: false,
  keys: keys.map((key) => ({ key, source: "default", warnings: [] })),
  ...rest,
});
const EXIT = command("exit", "Exit the monitor", ["X"]);
const NEXT = command("sessions.next", "Next session", ["Alt+Down", "Down"]);
const LIST = command("sessions.focus", "Open sessions drawer", ["Ctrl+S"]);
const TAKE = command("session.take_control", "Take control", ["T"]);
const FIXED = command("focus.next", "Focus next area", ["Tab"], { source: "fixed" });
const NONE = command("bell.toggle", "Toggle bell", []);

/** A press of `key`, with what is `held` or otherwise so. */
const press = (key: string, held: Partial<KeyboardEvent> = {}) => ({
  key,
  keyCode: 0,
  isComposing: false,
  ctrlKey: false,
  altKey: false,
  metaKey: false,
  shiftKey: false,
  repeat: false,
  ...held,
});
const CTRL = { ctrlKey: true };

/** The screen, what it asked for so far, and whether its connection is there. */
function screen(mac = false) {
  const asked: Change[] = [];
  const link = { there: true };
  const rebinding = new Rebinding((change) => (link.there ? asked.push(change) : undefined), mac);
  rebinding.told([EXIT, NEXT, LIST, TAKE, FIXED, NONE]);
  const answers = (code?: string, text: string | null = null, id = asked.length) =>
    rebinding.answered({ type: "result", id, error: code === undefined ? null : { code, text } });
  return { rebinding, asked, link, answers };
}

test("wkey_03: a key is captured and asked for, and what came of it is said", () => {
  const { rebinding, asked, answers } = screen();
  expect([rebinding.captures, rebinding.waits, rebinding.says]).toEqual([false, false, ""]);
  expect(rebinding.press(press("q"))).toBe(false);
  rebinding.change(EXIT);
  expect(rebinding.says).toBe("Press a key for Exit the monitor; Escape cancels");
  expect([rebinding.captures, rebinding.waits, rebinding.asks]).toEqual([true, false, undefined]);
  expect(rebinding.press(press("s", CTRL))).toBe(true);
  expect(asked).toEqual([["binding_set", { command: "exit", key: "Ctrl+S", replace: false }]]);
  // Until it is judged no other key goes anywhere.
  expect([rebinding.captures, rebinding.waits]).toEqual([true, true]);
  expect(rebinding.press(press("a"))).toBe(true);
  expect(asked.length).toBe(1);
  answers(undefined, null, 7);
  expect(rebinding.waits).toBe(true);
  answers();
  expect([rebinding.captures, rebinding.waits]).toEqual([false, false]);
  expect(rebinding.says).toBe("Ctrl+S is bound to Exit the monitor");
  // The keys are told after the answer, with what is to be known of the new one.
  const warnings = ["May not work"];
  rebinding.told([{ ...EXIT, keys: [...EXIT.keys, { key: "Ctrl+S", source: "saved", warnings }] }]);
  expect(rebinding.says).toBe("Ctrl+S is bound to Exit the monitor. May not work. Replaces the browser's Save page");
  // It may be told of the command no more.
  rebinding.told([]);
  expect(rebinding.says).toBe("Ctrl+S is bound to exit");
  // What the user does next is said instead.
  rebinding.change(TAKE);
  expect(rebinding.says).toBe("Set client.take_control_key instead");
  rebinding.reset(EXIT);
  expect(rebinding.says).toBe("");
});

test("wkey_03: what was bound is said until the user goes on", () => {
  const { rebinding, answers } = screen();
  rebinding.change(EXIT);
  rebinding.press(press("q"));
  answers();
  expect(rebinding.says).toBe("Q is bound to Exit the monitor");
  rebinding.over();
  expect(rebinding.says).toBe("");
});

test("wkey_03: Escape ends a capture, and a held key, a modifier and an input method's key are none", () => {
  const { rebinding, asked } = screen();
  rebinding.change(EXIT);
  expect(rebinding.press(press("Enter", { repeat: true }))).toBe(true);
  expect([rebinding.press(press("Shift")), rebinding.press(press("a", { metaKey: true }))]).toEqual([false, false]);
  expect(rebinding.press(press("a", { isComposing: true }))).toBe(false);
  expect(rebinding.captures).toBe(true);
  expect(rebinding.press(press("Escape"))).toBe(true);
  expect([rebinding.captures, rebinding.says, asked.length]).toEqual([false, "", 0]);
});

test("wkey_03: a refused key says why, and the next one is captured", () => {
  const { rebinding, asked, answers } = screen(true);
  rebinding.change(EXIT);
  rebinding.press(press("Tab"));
  answers("invalid", "Tab moves between areas");
  expect(rebinding.says).toBe("Tab moves between areas; press another key");
  expect(rebinding.captures).toBe(true);
  // On a Mac Option makes another character.
  rebinding.press(press("å", { altKey: true }));
  expect(asked[1]).toEqual(["binding_set", { command: "exit", key: "å", replace: false }]);
  answers();
  expect(rebinding.says).toBe("å is bound to Exit the monitor");
  expect(rebinding.captures).toBe(false);
});

test("wkey_03: a key of another command is taken from it only when that is confirmed", () => {
  const { rebinding, asked, answers } = screen();
  const conflict = (key: string, from: string) => {
    rebinding.change(EXIT);
    rebinding.press(press(key, CTRL));
    answers("conflict", from);
  };
  conflict("s", "sessions.focus");
  expect(rebinding.captures).toBe(false);
  expect(rebinding.asks).toEqual({
    title: "Replace key",
    asks: "Ctrl+S is bound to Open sessions drawer. Replace it? Open sessions drawer will lose this key. It will then be reachable only from the command palette.",
    does: "Replace",
  });
  rebinding.cancels();
  expect([rebinding.asks, asked.length]).toEqual([undefined, 1]);
  rebinding.confirms();
  expect(asked.length).toBe(1);
  conflict("d", "sessions.next");
  expect(rebinding.asks?.asks).toBe("Ctrl+D is bound to Next session. Replace it? Next session will lose this key.");
  // Another connection takes nothing from a question.
  rebinding.renews();
  rebinding.confirms();
  expect(asked[2]).toEqual(["binding_set", { command: "exit", key: "Ctrl+D", replace: true }]);
  answers();
  expect([rebinding.asks, rebinding.says]).toEqual([undefined, "Ctrl+D is bound to Exit the monitor"]);
  conflict("e", "later.command");
  expect(rebinding.asks?.asks).toBe("Ctrl+E is bound to later.command. Replace it? later.command will lose this key.");
});

test("wkey_03: a key is removed and a command reset at once, and all of them when that is confirmed", () => {
  const { rebinding, asked, answers } = screen();
  rebinding.remove(NEXT);
  // It captures nothing meanwhile.
  expect([rebinding.waits, rebinding.captures, rebinding.press(press("q"))]).toEqual([true, false, false]);
  answers();
  expect([rebinding.waits, rebinding.says]).toEqual([false, ""]);
  rebinding.remove(NONE);
  rebinding.reset(TAKE);
  answers();
  rebinding.resetAll();
  expect(rebinding.asks?.title).toBe("Reset all");
  expect(rebinding.asks?.does).toBe("Reset all");
  expect(rebinding.asks?.asks).toMatch(/every web view at once, and of every TUI/);
  expect(asked.length).toBe(2);
  rebinding.confirms();
  expect(rebinding.asks).toBeUndefined();
  expect(asked).toEqual([
    ["binding_remove", { command: "sessions.next", key: "Down" }],
    ["binding_reset", { command: "session.take_control" }],
    ["binding_reset", { command: null }],
  ]);
  answers();
  // The last key of a command with one.
  rebinding.remove(EXIT);
  expect(asked[3]).toEqual(["binding_remove", { command: "exit", key: "X" }]);
  answers("invalid", "Its key is fixed");
  expect(rebinding.says).toBe("Its key is fixed");
  // What was said is over with the next thing the user does.
  rebinding.resetAll();
  expect(rebinding.says).toBe("");
});

test("wkey_03: the keys of take control and of the focus commands cannot be changed here", () => {
  const { rebinding, asked } = screen();
  for (const [one, why] of [[TAKE, "Set client.take_control_key instead"], [FIXED, "Its key is fixed"]] as const) {
    expect(unchangeable(one)).toBe(why);
    for (const act of [() => rebinding.change(one), () => rebinding.remove(one)]) {
      rebinding.over();
      act();
      expect([rebinding.says, rebinding.captures]).toEqual([why, false]);
    }
  }
  expect([unchangeable(EXIT), asked.length]).toEqual([undefined, 0]);
  rebinding.change(EXIT);
  expect(rebinding.captures).toBe(true);
});

test("wkey_04: a change that cannot be saved is said, and holds", () => {
  const { rebinding, answers } = screen();
  rebinding.change(EXIT);
  rebinding.press(press("a", CTRL));
  answers("not_saved", "no room");
  expect(rebinding.says).toBe("Could not save key bindings: no room. The change holds until the web monitor restarts.");
  expect(rebinding.captures).toBe(false);
  rebinding.reset(EXIT);
  answers("not_saved");
  expect(rebinding.says).toStartWith("Could not save key bindings: .");
});

test("what a lost connection did not answer is given up, and nothing is asked without one", () => {
  const { rebinding, asked, link, answers } = screen();
  rebinding.renews();
  expect(rebinding.captures).toBe(false);
  rebinding.change(EXIT);
  rebinding.renews();
  expect(rebinding.captures).toBe(true);
  rebinding.press(press("a", CTRL));
  rebinding.renews();
  expect([rebinding.captures, rebinding.waits]).toEqual([false, false]);
  answers("conflict", "sessions.focus");
  expect(rebinding.asks).toBeUndefined();
  link.there = false;
  rebinding.change(EXIT);
  rebinding.press(press("a", CTRL));
  expect([rebinding.captures, rebinding.waits, asked.length]).toEqual([false, false, 1]);
});

test("wkey_02, wkey_04: what is to be known of a command is said", () => {
  expect(details(NONE, false)).toBe("");
  expect(details(LIST, false)).toBe("Ctrl+S: Replaces the browser's Save page");
  expect(details(LIST, true)).toBe("");
  expect(details(FIXED, false)).toBe("Its key is fixed");
  const warnings = ["This key may not reach the web monitor"];
  const keys: Bindable["keys"] = [
    { key: "Ctrl+W", source: "saved", warnings },
    { key: "Q", source: "saved", warnings: [] },
    { key: "Ctrl+F", source: "saved", warnings },
  ];
  expect(details({ ...EXIT, ignored: true, keys }, false)).toBe(
    "Its saved keys cannot be used and are ignored; Ctrl+W: This key may not reach the web monitor; Ctrl+F: This key may not reach the web monitor, Replaces the browser's Find in page",
  );
});
