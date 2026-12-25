// WKEY-01 and WKEY-02 of the web monitor acceptance documents at Contract:
// what becomes of a key press of the page. Each expectation is written from
// those rows and from "Routing a key" of the monitor's key document.
import { expect, test } from "bun:test";
import type { Bindings } from "../src/messages";
import { type Does, type Place, Router } from "../src/router";
import type { Key } from "../src/typing";

const everywhere = (id: string, ...keys: string[]) => ({
  id,
  name: id,
  group: "Monitor",
  source: "default" as const,
  ignored: false,
  session: null,
  scope: "everywhere" as const,
  keys: keys.map((key) => ({ key, source: "default" as const, warnings: [] })),
});
const BINDINGS: Bindings = {
  type: "bindings",
  prefix: "Ctrl+5",
  take_control: "T",
  commands: [
    everywhere("sessions.focus", "Ctrl+S"),
    everywhere("sessions.next", "Alt+Down", "Down"),
    everywhere("exit", "X"),
    { ...everywhere("session.take_control", "T"), scope: "placeholder" },
    { ...everywhere("session.revert_field", "Ctrl+S"), scope: "annotations_editor" },
  ],
  notice: null,
};

const ON: Does = { used: false };
const USED: Does = { used: true };

type Press = Key & { repeat: boolean };
function press(key: string, held: Partial<Press> = {}): Press {
  return { key, keyCode: 0, isComposing: false, ctrlKey: false, altKey: false, metaKey: false, shiftKey: false, repeat: false, ...held };
}
const ctrl = (key: string, held: Partial<Press> = {}) => press(key, { ctrlKey: true, ...held });
const PREFIX = ctrl("]");

function router(mode: "direct" | "prefixed" = "direct", bindings = BINDINGS, mac = false): Router {
  const router = new Router(mode, mac);
  router.at(bindings, mode, "one");
  return router;
}

/** What becomes of `keys`, one after the other. */
function presses(router: Router, keys: Press[], place: Place = "session", asking = false): Does[] {
  return keys.map((key) => router.press(key, place, asking ? "placeholder" : undefined));
}

test("a command's key is used up and runs it, and any other is the session's", () => {
  expect(presses(router(), [ctrl("s"), ctrl("a"), press("s"), press("Enter")])).toEqual([
    { used: true, run: "sessions.focus" },
    ON,
    ON,
    ON,
  ]);
});

test("in Prefixed mode it is the session's alone, and the command's after the prefix", () => {
  const keys = [ctrl("s"), PREFIX, ctrl("s")];
  expect(presses(router("prefixed"), keys)).toEqual([ON, USED, { used: true, run: "sessions.focus" }]);
});

test("after the prefix a key is sent on, or runs its command, or follows the prefix", () => {
  const direct = router();
  expect(presses(direct, [PREFIX, ctrl("s")])).toEqual([USED, ON]);
  expect(presses(direct, [PREFIX, press("x")])).toEqual([USED, { used: true, run: "exit" }]);
  expect(presses(direct, [PREFIX, press("z")])).toEqual([USED, { used: false, types: "\x1d" }]);
  expect(presses(direct, [PREFIX, PREFIX])).toEqual([USED, { used: true, types: "\x1d" }]);
  // Each is over with its second key.
  expect(presses(direct, [press("x")])).toEqual([ON]);
});

test("a modifier that is pressed for the next key does not end the prefix", () => {
  const keys = [PREFIX, press("Shift", { shiftKey: true }), press("AltGraph"), press("x")];
  expect(presses(router(), keys)).toEqual([USED, ON, ON, { used: true, run: "exit" }]);
});

test("a key that is held down runs its command once and is typed for as long as it is held", () => {
  const direct = router();
  const held = { repeat: true };
  expect(presses(direct, [ctrl("s"), ctrl("s", held), ctrl("s", held)])).toEqual([
    { used: true, run: "sessions.focus" },
    USED,
    USED,
  ]);
  // The prefix that is held down is one prefix.
  expect(presses(direct, [PREFIX, ctrl("]", held), press("x")])).toEqual([USED, USED, { used: true, run: "exit" }]);
  expect(presses(direct, [press("a"), press("a", held)])).toEqual([ON, ON]);
});

test("a prefix that waits is dropped when what the keys are for is another", () => {
  const direct = router();
  presses(direct, [PREFIX]);
  direct.at(BINDINGS, "direct", "one");
  expect(direct.waits).toBe(true);
  direct.at(BINDINGS, "direct", "other");
  expect(direct.waits).toBe(false);
  expect(presses(direct, [press("x")])).toEqual([ON]);
});

test("a new table and another mode hold for the next key", () => {
  const direct = router();
  const other = { ...BINDINGS, commands: [everywhere("exit", "Ctrl+Y")] };
  direct.at(other, "direct", "one");
  expect(presses(direct, [ctrl("y"), ctrl("s")])).toEqual([{ used: true, run: "exit" }, ON]);
  direct.at(other, "prefixed", "one");
  expect(presses(direct, [ctrl("y")])).toEqual([ON]);
});

test("with no table every key goes on", () => {
  const none = new Router("direct", false);
  // The first was held down already as the page began to hear.
  expect(presses(none, [press("x", { repeat: true }), ctrl("s"), PREFIX, press("x")])).toEqual([ON, ON, ON, ON]);
  expect(none.prefix).toBe("");
});

test("in the sidebar a key that is sent on goes to the session, and no other does", () => {
  const direct = router();
  expect(presses(direct, [PREFIX, ctrl("s")], "sidebar")).toEqual([USED, { used: true, types: "\x13" }]);
  expect(presses(direct, [PREFIX, PREFIX], "sidebar")).toEqual([USED, { used: true, types: "\x1d" }]);
  expect(presses(direct, [PREFIX, press("z")], "sidebar")).toEqual([USED, USED]);
  // Its own keys are its own.
  expect(presses(direct, [press("ArrowDown"), press("x")], "sidebar")).toEqual([ON, ON]);
  direct.sendNext();
  expect(presses(direct, [press("Enter")], "sidebar")).toEqual([{ used: true, types: "\r" }]);
});

test("elsewhere on the page nothing is sent to the session", () => {
  const direct = router();
  for (const second of [ctrl("s"), PREFIX, press("z")]) {
    expect(presses(direct, [PREFIX, second], "elsewhere")).toEqual([USED, USED]);
  }
});

test("the take-control key acts on the take control screen alone, and not after the prefix", () => {
  const direct = router();
  expect(presses(direct, [press("t")], "session", true)).toEqual([{ used: true, run: "session.take_control" }]);
  expect(presses(direct, [press("t")])).toEqual([ON]);
  expect(presses(direct, [PREFIX, press("t")], "session", true)).toEqual([USED, { used: false, types: "\x1d" }]);
});

test("Send next key sends one key, whatever it is bound to", () => {
  const direct = router();
  direct.sendNext();
  expect(presses(direct, [ctrl("s"), ctrl("s")])).toEqual([ON, { used: true, run: "sessions.focus" }]);
  direct.sendNext();
  expect(presses(direct, [PREFIX, PREFIX])).toEqual([{ used: true, types: "\x1d" }, USED]);
});

test("the key by which the browser pastes stays the browser's, unless a command has it", () => {
  const paste = ctrl("v", { keyCode: 86 });
  const direct = router();
  expect(presses(direct, [paste])).toEqual([ON]);
  // The prefix waits for what is pasted, and comes before it once.
  expect(presses(direct, [PREFIX, paste])).toEqual([USED, ON]);
  expect([direct.pasted("session"), direct.pasted("session")]).toEqual(["\x1d", ""]);
  direct.sendNext();
  expect(presses(direct, [paste])).toEqual([{ used: true, types: "\x16" }]);
  const bound = router("direct", { ...BINDINGS, commands: [everywhere("palette", "Ctrl+V")] });
  expect(presses(bound, [paste, PREFIX, paste])).toEqual([
    { used: true, run: "palette" },
    USED,
    { used: true, types: "\x16" },
  ]);
  const prefix = router("direct", { ...BINDINGS, prefix: "Ctrl+V" });
  expect(presses(prefix, [paste, paste])).toEqual([USED, { used: true, types: "\x16" }]);
  // On a Mac the command key pastes, and this is a key as any other.
  expect(presses(router("direct", BINDINGS, true), [PREFIX, paste])).toEqual([USED, { used: false, types: "\x1d" }]);
});

test("a paste elsewhere than in the session drops the prefix", () => {
  const direct = router();
  presses(direct, [PREFIX]);
  expect([direct.pasted("elsewhere"), direct.waits]).toEqual(["", false]);
});

test("a text without a key press is the key that a prefix waits for", () => {
  const direct = router();
  expect(direct.text("x")).toEqual(ON);
  for (const [text, does] of [
    ["x", { used: true, run: "exit" }],
    ["z", { used: false, types: "\x1d" }],
    ["\r", { used: false, types: "\x1d" }],
    ["xx", { used: false, types: "\x1d" }],
  ] as const) {
    presses(direct, [PREFIX]);
    expect([text, direct.text(text)]).toEqual([text, does]);
    expect(direct.waits).toBe(false);
  }
  direct.sendNext();
  expect([direct.text("x"), direct.text("x")]).toEqual([ON, ON]);
});

/** Every key that a text field keeps, elsewhere and on a Mac. */
const KEPT = {
  other: ["Ctrl+A", "Ctrl+C", "Ctrl+V", "Ctrl+X", "Ctrl+Y", "Ctrl+Z", "Ctrl+Shift+Z", "Ctrl+Left", "Ctrl+Right", "Ctrl+Home", "Ctrl+End", "Ctrl+Delete"],
  mac: ["Ctrl+A", "Ctrl+B", "Ctrl+D", "Ctrl+E", "Ctrl+F", "Ctrl+H", "Ctrl+K", "Ctrl+T", "Ctrl+Y", "Alt+Left", "Alt+Right", "Alt+Delete"],
};
const NAMES: Record<string, string> = { Left: "ArrowLeft", Right: "ArrowRight", Up: "ArrowUp", Down: "ArrowDown" };

/** The press of the key that the library calls `name`. */
function pressed(name: string): Press {
  const held = name.split("+");
  const key = held.pop() as string;
  const code = key.length === 1 ? key.charCodeAt(0) : 0;
  const own = NAMES[key] ?? (key.length === 1 && !held.includes("Shift") ? key.toLowerCase() : key);
  return press(own, { keyCode: code, ctrlKey: held.includes("Ctrl"), altKey: held.includes("Alt"), shiftKey: held.includes("Shift") });
}

test("a text field keeps the keys that edit text there, whatever command has them", () => {
  const letters = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"].flatMap((letter) => [`Ctrl+${letter}`, `Ctrl+Shift+${letter}`]);
  const named = ["Left", "Right", "Up", "Down", "Home", "End", "Delete"].flatMap((key) => [`Ctrl+${key}`, `Alt+${key}`]);
  const all = [...letters, ...named];
  const bindings = { ...BINDINGS, commands: all.map((key) => everywhere(key, key)) };
  for (const [mac, kept] of [
    [false, KEPT.other],
    [true, KEPT.mac],
  ] as const) {
    const direct = router("direct", bindings, mac);
    const goesOn = all.filter((key) => !direct.press(pressed(key), "text", undefined).used);
    expect(goesOn.sort(), `${mac}`).toEqual([...kept].sort());
    // Each is its command's anywhere else.
    for (const key of kept) {
      for (const place of ["session", "sidebar", "elsewhere"] as const) {
        expect(direct.press(pressed(key), place, undefined), `${key} ${place}`).toEqual({ used: true, run: key });
      }
    }
  }
});

test("in a text field a prefix that waits decides the next key, and the prefix is itself", () => {
  const bindings = { ...BINDINGS, prefix: "Ctrl+A", commands: [everywhere("clipboard.copy", "Ctrl+Y"), everywhere("palette", "Ctrl+P")] };
  const direct = router("direct", bindings);
  const text = (...keys: string[]) => presses(direct, keys.map(pressed), "text");
  expect(text("Ctrl+Y", "Ctrl+P")).toEqual([ON, { used: true, run: "palette" }]);
  expect(text("Ctrl+A")).toEqual([USED]);
  expect(direct.waits).toBe(true);
  // In the Direct mode a key with Ctrl is sent on after the prefix, and nothing goes to the session from here.
  expect(text("Ctrl+Y")).toEqual([USED]);
  const prefixed = router("prefixed", bindings);
  expect(presses(prefixed, ["Ctrl+A", "Ctrl+Y"].map(pressed), "text")).toEqual([USED, { used: true, run: "clipboard.copy" }]);
});

/** What becomes of `keys` that the page made for the key row, one after the other. */
function taps(router: Router, keys: Press[], place: Place = "session"): Does[] {
  return keys.map((key) => router.press(key, place, undefined, true));
}

test("WKEY-05: a key of the key row goes the way of a pressed key", () => {
  const direct = router();
  expect(taps(direct, [ctrl("s"), ctrl("a"), PREFIX, ctrl("s")])).toEqual([
    { used: true, run: "sessions.focus" },
    ON,
    USED,
    ON,
  ]);
  // The prefix may come from the row, and the key after it from a keyboard.
  expect([...taps(direct, [PREFIX]), ...presses(direct, [press("x")])]).toEqual([USED, { used: true, run: "exit" }]);
  expect([...presses(direct, [PREFIX]), ...taps(direct, [press("ArrowDown")])]).toEqual([
    USED,
    { used: true, run: "sessions.next" },
  ]);
});

test("WKEY-05: Ctrl+V of the key row is typed, for no browser pastes by it", () => {
  const paste = ctrl("v", { keyCode: 86 });
  for (const mac of [false, true]) {
    expect(taps(router("direct", BINDINGS, mac), [paste])).toEqual([{ used: true, types: "\x16" }]);
  }
  // The next one from a keyboard is the browser's again.
  const direct = router();
  expect([...taps(direct, [paste]), ...presses(direct, [paste])]).toEqual([{ used: true, types: "\x16" }, ON]);
});

test("WKEY-05: Alt of the key row is Alt on a Mac too, where Option is none", () => {
  const bindings = { ...BINDINGS, commands: [everywhere("sessions.focus", "Alt+S")] };
  const alt = press("s", { altKey: true });
  const mac = router("direct", bindings, true);
  expect(taps(mac, [alt])).toEqual([{ used: true, run: "sessions.focus" }]);
  expect(presses(mac, [alt])).toEqual([ON]);
});

test("whether the keys are for something else, and whether the next is decided, is told", () => {
  const router = new Router("direct", false);
  expect(router.at(BINDINGS, "direct", "one")).toBe(true);
  expect(router.at(BINDINGS, "direct", "one")).toBe(false);
  expect(router.sentOn).toBe(false);
  presses(router, [PREFIX]);
  expect(router.sentOn).toBe(true);
  expect(router.at(BINDINGS, "direct", "two")).toBe(true);
  expect(router.sentOn).toBe(false);
  router.sendNext();
  expect(router.sentOn).toBe(true);
});

test("WANN-04: in the annotations drawer its own keys win over every other, but not after a prefix", () => {
  const revert = { used: true, run: "session.revert_field" };
  for (const mode of ["direct", "prefixed"] as const) {
    const mine = router(mode);
    const inside = (key: Press) => mine.press(key, "text", "annotations_editor");
    expect([inside(ctrl("s")), inside(press("t"))]).toEqual([revert, ON]);
    expect(inside(PREFIX)).toEqual(USED);
    // Then it is what it is everywhere: the command's in the one mode, and nobody's in the other.
    expect(inside(ctrl("s"))).toEqual(mode === "prefixed" ? { used: true, run: "sessions.focus" } : USED);
  }
});
