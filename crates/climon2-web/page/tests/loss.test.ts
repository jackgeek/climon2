// WLOSS-02 and WLOSS-03 of the web monitor acceptance documents, as far as
// the page decides them without a browser: what the bar says for each close
// code, which time it names, and that nothing is sent once the connection is
// lost. Each expectation is written from those rows, from resolution #1015
// (items 3, 4 and 8) and from the close codes of the web view protocol. The
// clock is the test's.
import { expect, test } from "bun:test";
import { Loss, clock, reason, typed } from "../src/loss";

/** A clock that reads what the test set. */
function still(at: number) {
  const time = { at };
  return { time, now: () => time.at };
}

test("wloss_02: the bar has the agreed words, and the web monitor's reason when it gave one", () => {
  expect(reason(4001)).toBe("The web monitor is restarting");
  expect(reason(4002)).toBe("The web monitor was stopped");
  expect(reason(4004)).toBe("This address is no longer served");
  // A socket that ended with no code, with the browser's own, or with one
  // whose wording is another ticket's.
  for (const code of [undefined, 1000, 1005, 1006, 4000, 4003, 4005, 4006, 4007, 4008]) {
    expect(reason(code)).toBe("Connection lost. Reconnecting...");
  }
});

test("wloss_02: a time of day is written with two digits for each part", () => {
  expect(clock(new Date(2030, 0, 1, 9, 5, 7))).toBe("09:05:07");
  expect(clock(new Date(2030, 0, 1, 23, 59, 58))).toBe("23:59:58");
  expect(clock(new Date(2030, 0, 1, 0, 0, 0))).toBe("00:00:00");
});

test("wloss_02: the last update is when something last came, not when the loss was found", () => {
  const { time, now } = still(1000);
  const loss = new Loss(now);
  expect(loss.lost).toBeUndefined();
  time.at = 4000;
  loss.heard();
  time.at = 19_000;
  const lost = { says: "The web monitor was stopped", heard: 4000 };
  expect(loss.lose(4002)).toEqual(lost);
  expect(loss.lost).toEqual(lost);
});

test("wloss_02: a connection on which nothing came was last heard of when it began", () => {
  const { time, now } = still(1000);
  const loss = new Loss(now);
  time.at = 16_000;
  loss.lose(undefined);
  expect(loss.lost).toEqual({ says: "Connection lost. Reconnecting...", heard: 1000 });
});

test("wloss_02: a connection is lost once, and nothing that comes later changes what is said", () => {
  const { time, now } = still(0);
  const loss = new Loss(now);
  loss.lose(4001);
  time.at = 500;
  loss.heard();
  const lost = { says: "The web monitor is restarting", heard: 0 };
  expect(loss.lose(4002)).toEqual(lost);
  expect(loss.lost).toEqual(lost);
});

test("wloss_03: what is sent goes on until the connection is lost, and nowhere from then on", () => {
  const sent: string[] = [];
  const loss = new Loss(() => 0);
  const send = loss.sends((message: string) => sent.push(message));
  send("one");
  send("two");
  expect(sent).toEqual(["one", "two"]);
  loss.lose(undefined);
  send("three");
  send("four");
  // Nothing is kept either: there is nothing that could be sent later.
  expect(sent).toEqual(["one", "two"]);
});

/** A key as the browser tells of it, with nothing held unless `held` says so. */
function key(key: string, held: Partial<Record<"ctrlKey" | "metaKey" | "altKey", boolean>> = {}) {
  return { key, ctrlKey: false, metaKey: false, altKey: false, ...held };
}

test("wloss_03: a key that would be typed is thrown away, and no key that reads or is the browser's", () => {
  for (const one of ["a", "Z", " ", "Enter", "Backspace", "Tab", "Escape", "F5", "Delete", "Dead", "Process"]) {
    expect([one, typed(key(one))]).toEqual([one, true]);
  }
  // The keys that move the user in what they read.
  const reads = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "PageUp", "PageDown", "Home", "End"];
  for (const one of reads) {
    expect([one, typed(key(one))]).toEqual([one, false]);
  }
  // A key alone that only changes what the next one gives.
  const modifiers = ["Shift", "Control", "Alt", "AltGraph", "Meta", "CapsLock", "NumLock", "ScrollLock", "Fn"];
  for (const one of modifiers) {
    expect([one, typed(key(one))]).toEqual([one, false]);
  }
  // The browser's own, such as its copy.
  for (const held of [{ ctrlKey: true }, { metaKey: true }, { altKey: true }]) {
    expect([held, typed(key("c", held))]).toEqual([held, false]);
  }
});
