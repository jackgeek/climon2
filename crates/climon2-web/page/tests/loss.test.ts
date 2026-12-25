// WLOSS-02 and WLOSS-03 of the web monitor acceptance documents, as far as
// the page decides them without a browser: what the bar says for each close
// code, which time it names, and that nothing is sent once the connection is
// lost. WLOSS-05 is here too: when what the page shows is emptied. Each
// expectation is written from those rows, from resolution #1015 (items 3, 4,
// 6, 8 and 19) and from the close codes of the web view protocol. The clock
// is the test's, and the timers are Bun's fake ones.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { KEPT, Loss, type Lost, Outage, clock, offered, typed } from "../src/loss";

beforeEach(() => jest.useFakeTimers());
afterEach(() => {
  jest.clearAllTimers();
  jest.useRealTimers();
});

/** A clock that reads what the test set. */
function still(at: number) {
  const time = { at };
  return { time, now: () => time.at };
}

test("wloss_02: the bar has the agreed words, and the web monitor's reason when it gave one", () => {
  const says = (code: number | undefined) => new Outage(() => 1, () => {}).ends(code, 1).says;
  expect(says(4001)).toBe("The web monitor is restarting");
  expect(says(4002)).toBe("The web monitor was stopped");
  expect(says(4004)).toBe("This address is no longer served");
  expect(says(4005)).toBe("Closed because too many web views were open");
  expect(says(4006)).toBe("The web monitor has no room for another web view");
  expect(says(4007)).toBe("Connection closed because of an error");
  // A socket that ended with no code, with the browser's own, with one that
  // no bar is shown for, or with one that the page does not know.
  for (const code of [undefined, 1000, 1005, 1006, 1011, 4000, 4003, 4008, 4999]) {
    expect(says(code)).toBe("Connection lost. Reconnecting...");
  }
});

test("wmsg_07: the page tries again but after 4005, 4006 and 4007, which leave it to its user", () => {
  for (const code of [undefined, 1000, 1005, 1006, 1011, 4001, 4002, 4004, 4008, 4999]) {
    expect(offered(code), `${code}`).toBe("retry");
  }
  expect([4005, 4006, 4007].map(offered)).toEqual(["reconnect", "reconnect", "reload"]);
});

test("wloss_06: the last reason and the time of the loss stay while attempts fail, and go when a connection is there", () => {
  const outage = new Outage(() => 20_000, () => {});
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
  const outage = new Outage(() => 0, () => {});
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

/** An outage on a clock of the test's, and each time the page was emptied: when, and what the bar says from then on. */
function outage(at: number) {
  const { time, now } = still(at);
  const emptied: [at: number, lost: Lost][] = [];
  const outage = new Outage(now, (lost) => void emptied.push([time.at, lost]));
  return {
    outage,
    emptied,
    /** `millis` pass, and every timer is run at its own time. */
    passes(millis: number) {
      for (let left = millis; left > 0; left -= 1) {
        time.at += 1;
        jest.advanceTimersByTime(1);
      }
    },
    /** The page sleeps for `millis`: its clock goes on and its timers do not. */
    sleeps(millis: number) {
      time.at += millis;
    },
  };
}

test("wloss_05: what the page shows is kept for ten minutes", () => {
  expect(KEPT).toBe(600_000);
});

test("wloss_05: the page is emptied ten minutes after it was last told something, and not a millisecond before", () => {
  // The loss was found 15 seconds after the last that came: the ten minutes count from that, not from the loss.
  const one = outage(115_000);
  one.outage.ends(4001, 100_000);
  one.passes(KEPT - 15_001);
  expect(one.emptied).toEqual([]);
  one.passes(1);
  // The reason stays, and the time of what was shown goes with what was shown.
  expect(one.emptied).toEqual([[100_000 + KEPT, { says: "The web monitor is restarting", heard: undefined }]]);
  // It is emptied once.
  one.passes(2 * KEPT);
  one.outage.looks();
  expect(one.emptied.length).toBe(1);
});

test("wloss_05: attempts that fail meanwhile neither move the ten minutes nor bring the time back afterwards", () => {
  const one = outage(1000);
  one.outage.ends(undefined, 1000);
  one.passes(300_000);
  one.outage.ends(1006);
  one.outage.ends(4002, 301_000);
  one.passes(299_999);
  expect(one.emptied).toEqual([]);
  one.passes(1);
  expect(one.emptied).toEqual([[601_000, { says: "The web monitor was stopped", heard: undefined }]]);
  expect(one.outage.ends(1006, 700_000)).toEqual({ says: "The web monitor was stopped", heard: undefined });
  one.passes(2 * KEPT);
  expect(one.emptied.length).toBe(1);
});

test("wloss_05: a connection that is there again within the ten minutes keeps what the page shows, and the next loss counts anew", () => {
  const one = outage(0);
  one.outage.ends(undefined, 0);
  one.passes(KEPT - 1);
  one.outage.over();
  one.passes(KEPT);
  one.outage.looks();
  expect(one.emptied).toEqual([]);
  one.outage.ends(undefined, KEPT + 5000);
  one.passes(5000);
  expect(one.emptied).toEqual([]);
  one.passes(1);
  expect(one.emptied.map(([at]) => at)).toEqual([2 * KEPT + 5000]);
});

test("wloss_05: a page that slept over the bound is emptied by its first look, before its timers run", () => {
  const one = outage(0);
  one.outage.ends(undefined, 0);
  one.sleeps(KEPT - 1);
  one.outage.looks();
  expect(one.emptied).toEqual([]);
  one.sleeps(1);
  one.outage.looks();
  expect(one.emptied).toEqual([[KEPT, { says: "Connection lost. Reconnecting...", heard: undefined }]]);
  // The timer that was set before the sleep finds nothing left to do.
  one.passes(KEPT);
  expect(one.emptied.length).toBe(1);
});

test("wloss_05: a look that comes early leaves the page as it is, and the page is still emptied in time", () => {
  const one = outage(0);
  one.outage.ends(undefined, 0);
  one.passes(400_000);
  one.outage.looks();
  one.passes(199_999);
  expect(one.emptied).toEqual([]);
  one.passes(1);
  expect(one.emptied.map(([at]) => at)).toEqual([KEPT]);
});

test("wloss_05: a page that finds its loss after it slept for longer is emptied as the loss is found", () => {
  const one = outage(0);
  one.sleeps(KEPT);
  expect(one.outage.ends(undefined, 0)).toEqual({ says: "Connection lost. Reconnecting...", heard: undefined });
  expect(one.emptied).toEqual([[KEPT, { says: "Connection lost. Reconnecting...", heard: undefined }]]);
});

test("wloss_05: a page that never showed anything has nothing to empty, and neither has one that is connected", () => {
  const one = outage(0);
  one.outage.looks();
  one.outage.ends(1006);
  one.passes(2 * KEPT);
  one.outage.looks();
  expect(one.emptied).toEqual([]);
});

test("wloss_05: the page waits for the ten minutes once, however often it looks, and not at all once it is connected or emptied", () => {
  const one = outage(0);
  expect(jest.getTimerCount()).toBe(0);
  one.outage.ends(undefined, 0);
  one.outage.ends(1006);
  one.outage.looks();
  one.outage.looks();
  expect(jest.getTimerCount()).toBe(1);
  one.outage.over();
  expect(jest.getTimerCount()).toBe(0);
  one.outage.ends(undefined, 0);
  one.passes(KEPT);
  expect(one.emptied.length).toBe(1);
  expect(jest.getTimerCount()).toBe(0);
});
