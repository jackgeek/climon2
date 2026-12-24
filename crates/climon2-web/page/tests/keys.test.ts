// The default keys of Direct mode (docs/tui/keyboard.md) for the commands
// the page has.
import { expect, test } from "bun:test";
import { type Press, command } from "../src/keys";

function press(key: string, held: Partial<Press> = {}): Press {
  return { key, ctrlKey: true, altKey: false, metaKey: false, shiftKey: false, ...held };
}

test("the page's commands run by their default keys", () => {
  expect(command(press("s"), "direct")).toBe("sessions.focus");
  expect(command(press("g"), "direct")).toBe("sessions.large");
  expect(command(press("o"), "direct")).toBe("drawers.toggle");
  // As with Caps Lock on.
  expect(command(press("S"), "direct")).toBe("sessions.focus");
});

test("any other key goes to the session", () => {
  const others = [
    press("a"),
    press("s", { ctrlKey: false }),
    press("s", { altKey: true }),
    press("s", { metaKey: true }),
    press("s", { shiftKey: true }),
  ];
  for (const other of others) {
    expect(command(other, "direct")).toBeUndefined();
  }
});

test("in Prefixed mode a key alone is the session's", () => {
  expect(command(press("s"), "prefixed")).toBeUndefined();
});
