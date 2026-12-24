// WLOSS-02 and WLOSS-03 of the web monitor acceptance documents, as far as
// the page decides them without a browser: what the bar says for each close
// code, which time it names, and that nothing is sent once the connection is
// lost. Each expectation is written from those rows, from resolution #1015
// (items 3, 4 and 8) and from the close codes of the web view protocol. The
// clock is the test's.
import { expect, test } from "bun:test";
import { Loss, Outage, clock, typed } from "../src/loss";

/** A clock that reads what the test set. */
function still(at: number) {
  const time = { at };
  return { time, now: () => time.at };
}

test("wloss_02: the bar has the agreed words, and the web monitor's reason when it gave one", () => {
  const says = (code: number | undefined) => new Outage().ends(code, 1).says;
  expect(says(4001)).toBe("The web monitor is restarting");
  expect(says(4002)).toBe("The web monitor was stopped");
  expect(says(4004)).toBe("This address is no longer served");
  expect(says(4005)).toBe("Closed because too many web views were open");
  // A socket that ended with no code, with the browser's own, or with one
  // whose wording is another ticket's.
  for (const code of [undefined, 1000, 1005, 1006, 4000, 4003, 4006, 4007, 4008]) {
    expect(says(code)).toBe("Connection lost. Reconnecting...");
  }
});

test("wloss_06: the last reason and the time of the loss stay while attempts fail, and go when a connection is there", () => {
  const outage = new Outage();
  expect(outage.ends(4001, 4000)).toEqual({ says: "The web monitor is restarting", heard: 4000 });
  // An attempt that fails has no time of its own, and one that got as far
  // as a connection changes nothing of what the page shows.
  expect(outage.ends(1006)).toEqual({ says: "The web monitor is restarting", heard: 4000 });
  expect(outage.ends(undefined, 9000)).toEqual({ says: "The web monitor is restarting", heard: 4000 });
  expect(outage.ends(4002)).toEqual({ says: "The web monitor was stopped", heard: 4000 });
  outage.over();
  expect(outage.ends(1006, 20_000)).toEqual({ says: "Connection lost. Reconnecting...", heard: 20_000 });
});

test("a page that never was connected has no time of a last update", () => {
  const outage = new Outage();
  expect(outage.ends(1006)).toEqual({ says: "Connection lost. Reconnecting...", heard: undefined });
  expect(outage.ends(undefined, 5000).heard).toBeUndefined();
});

test("wloss_02: a time of day is written with two digits for each part", () => {
  expect(clock(new Date(2030, 0, 1, 9, 5, 7))).toBe("09:05:07");
  expect(clock(new Date(2030, 0, 1, 23, 59, 58))).toBe("23:59:58");
  expect(clock(new Date(2030, 0, 1, 0, 0, 0))).toBe("00:00:00");
});

test("wloss_02: the last update is when something last came, not when the loss was found", () => {
  const { time, now } = still(1000);
  const loss = new Loss(now);
  loss.arrives();
  time.at = 4000;
  loss.heard();
  time.at = 19_000;
  expect(loss.quiet).toBe(15_000);
  expect(loss.lose()).toBe(4000);
});

test("wloss_02: a connection on which nothing came was last heard of when it began", () => {
  const { time, now } = still(1000);
  const loss = new Loss(now);
  loss.arrives();
  time.at = 16_000;
  expect(loss.quiet).toBe(15_000);
  expect(loss.lose()).toBe(1000);
});

test("wloss_06: a connection that ends before it told its state was never there, and names no time", () => {
  const loss = new Loss(() => 1000);
  expect(loss.there).toBe(false);
  expect(loss.lose()).toBeUndefined();
  expect(loss.there).toBe(false);
});

test("wloss_03: what is sent goes on while the connection is there, and nowhere before and after", () => {
  const sent: string[] = [];
  const loss = new Loss(() => 0);
  const send = loss.sends((message: string) => sent.push(message));
  send("early");
  expect(sent).toEqual([]);
  loss.arrives();
  expect(loss.there).toBe(true);
  send("one");
  send("two");
  expect(sent).toEqual(["one", "two"]);
  loss.lose();
  expect(loss.there).toBe(false);
  send("three");
  send("four");
  // Nothing is kept either: there is nothing that could be sent later.
  expect(sent).toEqual(["one", "two"]);
});

test("wloss_03: another connection sends nothing of what was typed on the one before it, or between the two", () => {
  const sent: string[] = [];
  const connection = (name: string) => {
    const loss = new Loss(() => 0);
    return { loss, send: loss.sends((message: string) => sent.push(`${name} ${message}`)) };
  };
  const [old, next] = [connection("old"), connection("next")];
  old.loss.arrives();
  old.loss.lose();
  old.send("a");
  next.send("b");
  next.loss.arrives();
  old.send("c");
  next.send("d");
  expect(sent).toEqual(["next d"]);
});

/** A key as the browser tells of it, with nothing held unless `held` says so. */
function key(key: string, held: Partial<Record<"ctrlKey" | "metaKey" | "altKey", boolean>> = {}) {
  return { key, ctrlKey: false, metaKey: false, altKey: false, ...held };
}

test("wloss_03: a key that would be typed is thrown away, and none that is the browser's or types nothing alone", () => {
  for (const one of ["a", "Z", " ", "Enter", "Backspace", "Tab", "Escape", "F5", "Delete", "Dead", "Process"]) {
    expect([one, typed(key(one))]).toEqual([one, true]);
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
