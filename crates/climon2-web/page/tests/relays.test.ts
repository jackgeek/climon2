import { expect, test } from "bun:test";
import { origin, slot, trouble } from "../src/relays";
import type { Relay } from "../src/messages";

const [YAK, LAPTOP, LOCAL] = ["aa".repeat(32), "bb".repeat(32), "cc".repeat(32)];

function relay(relay: string, name: string, down = false): Relay {
  return { relay, name, down };
}

/** Three relays, the last of them called as this machine is. */
const RELAYS = [relay(YAK, "yak"), relay(LAPTOP, "laptop", true), relay(LOCAL, "local")];

test("a session comes from the relay that its reference begins with, or from this machine", () => {
  expect(origin("0d5c")).toBe("");
  expect(origin(`${LAPTOP}/0d5c`)).toBe(LAPTOP);
  // What is behind the first `/` is the session's own.
  expect(origin("a/b/c")).toBe("a");
});

test("the slot has a mark for this machine and one for each relay, in order, and fills the one of the selected session", () => {
  const marks = (selected: string | null) => slot(RELAYS, selected, false)?.marks.map(({ source }) => source);
  expect(marks("0d5c")).toEqual([true, false, false, false]);
  expect(marks(`${YAK}/0d5c`)).toEqual([false, true, false, false]);
  expect(marks(`${LOCAL}/0d5c`)).toEqual([false, false, false, true]);
  // With no session selected no mark is filled, nor for a session of a relay that is not listed.
  expect(marks(null)).toEqual([false, false, false, false]);
  expect(marks(`${"dd".repeat(32)}/0d5c`)).toEqual([false, false, false, false]);
});

test("a mark is a relay's by its name, and this machine's has none, whatever a relay is called", () => {
  const made = slot(RELAYS, `${LOCAL}/0d5c`, false);
  expect(made?.marks.map(({ name }) => name)).toEqual([null, "yak", "laptop", "local"]);
  expect(made?.marks.map(({ down }) => down)).toEqual([false, false, true, false]);
  expect(made?.says).toBe("Selected session comes from the relay local. Link down: laptop.");
  expect(slot(RELAYS, "0d5c", false)?.says).toBe("Selected session comes from this machine. Link down: laptop.");
});

test("the slot says in words what its marks show", () => {
  const up = [relay(YAK, "yak"), relay(LAPTOP, "laptop")];
  expect(slot(up, null, false)?.says).toBe("No session selected.");
  expect(slot(up, `${YAK}/1`, false)?.says).toBe("Selected session comes from the relay yak.");
  const down = [relay(YAK, "yak", true), relay(LAPTOP, "laptop", true)];
  expect(slot(down, null, true)?.says).toBe(
    "No session selected. Link down: yak, laptop. Relay changes not followed.",
  );
  expect(slot(up, "1", true)?.says).toBe("Selected session comes from this machine. Relay changes not followed.");
});

test("the slot says whether changes are not followed, and there is none without a relay", () => {
  expect(slot(RELAYS, null, false)?.notice).toBe(false);
  expect(slot(RELAYS, null, true)?.notice).toBe(true);
  expect(slot([], "0d5c", false)).toBeNull();
  expect(slot([], "0d5c", true)).toBeNull();
});

test("the strip has one mark with the count of relays that are down, only while something is wrong", () => {
  const up = [relay(YAK, "yak"), relay(LAPTOP, "laptop")];
  expect(trouble(up, false)).toBeNull();
  expect(trouble([], false)).toBeNull();
  expect(trouble(RELAYS, false)).toEqual({ text: "○ 1", says: "1 relay link down" });
  const both = [relay(YAK, "yak", true), relay(LAPTOP, "laptop", true)];
  expect(trouble(both, false)).toEqual({ text: "○ 2", says: "2 relay links down" });
  expect(trouble(both, true)).toEqual({ text: "○ 2", says: "2 relay links down. Relay changes not followed" });
  expect(trouble(up, true)).toEqual({ text: "○ 0", says: "Relay changes not followed" });
});
