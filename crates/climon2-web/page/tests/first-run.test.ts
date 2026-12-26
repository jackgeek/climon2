// The first-run hint (WPREF-04 of the web monitor acceptance documents;
// resolutions #1137, #1141, item 13, and #1142, item 30): what it says, when
// it is shown, and when it has been. The page is a stand-in that shows what
// it is asked to, or not, and the timers are Bun's fake ones, which the test
// moves.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import type { Command } from "../src/commands";
import { FirstRun, HINT, type Known, SHOWN, words } from "../src/first-run";
import type { Toast } from "../src/messages";

beforeEach(() => jest.useFakeTimers());
afterEach(() => jest.useRealTimers());

const command = (id: string, ...keys: string[]): Command => ({
  ...{ id, name: id, session: null, scope: "everywhere" },
  keys: keys.map((key) => ({ key, source: key === "Tab" ? "fixed" : "default", warnings: [] })),
});
const TAB = command("focus.next", "Tab");
const bindings = (...commands: Command[]) => ({ prefix: "Ctrl+5", commands });

/** A home that has not shown the hint, on a wide page with a keyboard, but for `rest`. */
const known = (rest: Partial<Known> = {}): Known => ({
  setup: { show_key_hints: true },
  now: { first_run_hint_shown: false, key_mode: "direct" },
  layout: { wide: true, touch: false },
  bindings: bindings(command("exit", "X"), command("palette", "Ctrl+P", "P"), TAB),
  ...rest,
});

test("wpref_04: with a keyboard it names the first key of each command as it is pressed in the mode", () => {
  const says = "Press Ctrl+P for commands, and Ctrl+5 then Tab to leave the session";
  expect(words(known())).toBe(says);
  expect(words(known({ layout: { wide: false, touch: false } }))).toBe(says);
  const prefixed = { first_run_hint_shown: false, key_mode: "prefixed" } as const;
  expect(words(known({ now: prefixed }))).toBe("Press Ctrl+5 then Ctrl+P for commands, and Ctrl+5 then Tab to leave the session");
  const other = { prefix: "Ctrl+B", commands: [TAB, command("palette", "Ctrl+K")] };
  expect(words(known({ bindings: other }))).toBe("Press Ctrl+K for commands, and Ctrl+B then Tab to leave the session");
});

test("wpref_04: a command with no key is not named, and with none there is no hint", () => {
  expect(words(known({ bindings: bindings(command("palette"), TAB) }))).toBe("Press Ctrl+5 then Tab to leave the session");
  expect(words(known({ bindings: bindings(command("palette", "Ctrl+P")) }))).toBe("Press Ctrl+P for commands");
  expect(words(known({ bindings: bindings() }))).toBeUndefined();
});

test("wpref_04: on a touch device it says what to tap in the layout, and no key", () => {
  expect(words(known({ layout: { wide: false, touch: true } }))).toBe(
    "Tap ☰ (Sessions and commands) for commands and to leave the session",
  );
  expect(words(known({ layout: { wide: true, touch: true } }))).toBe(
    "Tap Commands, the first button of the toolbar, or ☰ (Sessions and commands) to leave the session",
  );
});

test("wpref_04: there is none once it was shown, with key hints off, or before the keys are known", () => {
  for (const layout of [known().layout, { wide: false, touch: true }]) {
    expect(words(known({ layout, now: { first_run_hint_shown: true, key_mode: "direct" } }))).toBeUndefined();
    expect(words(known({ layout, setup: { show_key_hints: false } }))).toBeUndefined();
    expect(words(known({ layout, bindings: undefined }))).toBeUndefined();
  }
});

/** The hint on a page where it says `says`, until the test says otherwise. */
function page() {
  const page: { says: string | undefined; toast: Toast | null; room: boolean } = { says: "Press F1", toast: null, room: true };
  /** What the page was asked to show, by its text, and how often the hint was said to have been shown. */
  const log: (string | null)[] = [];
  const first: FirstRun = new FirstRun({
    words: () => page.says,
    shows(toast) {
      page.toast = toast;
      log.push(toast && toast.text);
      // What the page shows has changed, if it has room for a toast.
      if (page.room) {
        first.looks();
      }
    },
    shown() {
      // From now on nobody is to be shown it.
      page.says = undefined;
      log.push("shown");
      first.looks();
    },
  });
  return { page, first, took: () => log.splice(0) };
}
const theirs: Toast = { ...{ id: 4, kind: "attention", session: "b/a", machine: null, state: null, text: "theirs" }, detail: null, remaining_ms: 3000 };

test("wpref_04: it comes once the load screen has gone, has shown once it was drawn, and goes when its time is over", () => {
  const { page: around, first, took } = page();
  first.looks();
  first.begins(1600);
  first.looks();
  jest.advanceTimersByTime(1599);
  expect(took()).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(took()).toEqual(["Press F1"]);
  expect(around.toast).toEqual({
    ...{ id: HINT, kind: "hint", session: null, machine: null, state: null, text: "Press F1" },
    ...{ detail: null, remaining_ms: SHOWN },
  });
  // It waits for a clear spot for as long as that takes.
  jest.advanceTimersByTime(60_000);
  first.looks();
  expect(took()).toEqual([]);
  first.appears();
  expect(took()).toEqual(["shown"]);
  jest.advanceTimersByTime(SHOWN - 1);
  first.looks();
  expect(took()).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(took()).toEqual([null]);
  first.looks();
  // Nor does the next connection bring it back, whatever its web monitor says.
  around.says = "Press F1";
  first.begins(0);
  jest.advanceTimersByTime(60_000);
  first.looks();
  expect(took()).toEqual([]);
});

test("wpref_04: until it is drawn it follows the keys, and goes when another browser has shown it", () => {
  const { page: around, first, took } = page();
  first.begins(0);
  jest.advanceTimersByTime(0);
  around.says = "Press F2";
  first.looks();
  around.says = undefined;
  first.looks();
  first.looks();
  expect(took()).toEqual(["Press F1", "Press F2", null]);
});

test("wpref_04: it comes after a toast of the web monitor's that never found room", () => {
  const { page: around, first, took } = page();
  around.room = false;
  first.begins(0);
  first.tells(theirs);
  jest.advanceTimersByTime(0);
  first.tells(null);
  expect(took()).toEqual(["theirs", null, "Press F1"]);
});

test("wpref_04: a toast of the web monitor's goes first, and it has its whole time after that", () => {
  const { page: around, first, took } = page();
  // One that comes under the load screen does not keep it away.
  first.begins(1600);
  first.tells(theirs);
  jest.advanceTimersByTime(1600);
  expect(took()).toEqual(["theirs"]);
  first.looks();
  expect(took()).toEqual([]);
  first.tells(null);
  expect(took()).toEqual([null, "Press F1"]);
  first.appears();
  jest.advanceTimersByTime(SHOWN - 1);
  first.tells(theirs);
  jest.advanceTimersByTime(60_000);
  expect(took()).toEqual(["shown", "theirs"]);
  first.tells(null);
  expect(took()).toEqual([null, "Press F1"]);
  // It is drawn once more, and once more after it lost its spot.
  first.appears();
  jest.advanceTimersByTime(SHOWN - 1);
  first.appears();
  jest.advanceTimersByTime(SHOWN - 1);
  expect(took()).toEqual(["shown", "shown"]);
  jest.advanceTimersByTime(1);
  expect(took()).toEqual([null]);
  first.tells(theirs);
  first.tells(null);
  expect(took()).toEqual(["theirs", null]);
  expect(around.toast).toBeNull();
});

test("wpref_04: dismissed it is over, and one that a lost connection kept waiting comes with the next", () => {
  const { first, took } = page();
  first.begins(1600);
  jest.advanceTimersByTime(1000);
  first.tells(theirs);
  // The next connection has told no toast.
  first.begins(700);
  jest.advanceTimersByTime(699);
  expect(took()).toEqual(["theirs"]);
  jest.advanceTimersByTime(1);
  expect(took()).toEqual(["Press F1"]);
  first.begins(0);
  jest.advanceTimersByTime(0);
  expect(took()).toEqual(["Press F1"]);
  first.appears();
  first.stops();
  jest.advanceTimersByTime(60_000);
  first.looks();
  expect(took()).toEqual(["shown"]);
});
