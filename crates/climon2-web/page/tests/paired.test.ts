// WREV-05 and WREV-06 of the web monitor acceptance documents, in the
// page's logic: what the list of paired browsers says of each, which one it
// marks, how a name is cleaned on its way in and before it is shown, and
// what the user is told of each answer. Each expectation is written from
// those rows, from resolution #1132, items 4 and 15 to 20, and from the web
// view protocol's pages for `browsers`, `browser_rename`, `browser_revoke`,
// `pairing_start` and `pairing_approve`.
import { expect, test } from "bun:test";
import type { Browser } from "../src/messages";
import { Answers, NAME_MOST, cards, named, summary, when } from "../src/paired";

/** Seconds since the Unix epoch of a moment of the local day. */
const at = (...moment: [number, number, number, number, number]) =>
  new Date(...moment).getTime() / 1000;

const OWN = { browser: "5f2c91ab", address: "http://localhost:7280" };

function browser(rest: Partial<Browser> = {}): Browser {
  return {
    id: "5f2c91ab",
    name: "Phone",
    address: "http://localhost:7280",
    paired: at(2030, 0, 1, 9, 5),
    last_used: at(2030, 0, 2, 18, 30),
    views: 0,
    since: null,
    notifications: false,
    notifications_working: false,
    notifications_ended: false,
    hide_names: false,
    ...rest,
  };
}

test("a name is kept without control characters and without the spaces around it", () => {
  const controls = Array.from({ length: 0xa0 }, (_, code) => String.fromCodePoint(code))
    .filter((character) => character < " " || character >= "\u007f")
    .join("");
  expect(controls.length).toBe(65);
  expect(named(controls)).toBe("");
  expect(named(`a${controls}b`)).toBe("ab");
  expect(named("\u001b[31mred\u001b[0m\r\nnext")).toBe("[31mred[0mnext");
  expect(named("  My phone \t")).toBe("My phone");
  expect(named(" \u0000 ")).toBe("");
  // The characters on either side of the controls stay.
  expect(named("\u001f \u0020~\u007f\u00a1\u009f\u00a0x")).toBe("~\u00a1\u00a0x");
  for (const text of ["Jo's phone", "Büro-Laptop", "電話 2", "телефон", "🦊", "<b>&amp;</b>"]) {
    expect(named(text)).toBe(text);
  }
});

test("a name is cut to 64 bytes, between two characters", () => {
  expect(NAME_MOST).toBe(64);
  expect(named("a".repeat(64))).toBe("a".repeat(64));
  expect(named("a".repeat(65))).toBe("a".repeat(64));
  // Two bytes each: 32 fit, and half of one is never kept.
  expect(named("é".repeat(40))).toBe("é".repeat(32));
  expect(named(`a${"é".repeat(40)}`)).toBe(`a${"é".repeat(31)}`);
  // Three and four bytes each.
  expect(named("電".repeat(30))).toBe("電".repeat(21));
  expect(named("🦊".repeat(20))).toBe("🦊".repeat(16));
  expect(named(`abc${"🦊".repeat(20)}`)).toBe(`abc${"🦊".repeat(15)}`);
  // A space that the cut leaves at the end goes too.
  expect(named(`${"a".repeat(63)} b`)).toBe("a".repeat(63));
  // The spaces around it do not count.
  expect(named(`   ${"a".repeat(64)}   `)).toBe("a".repeat(64));
});

test("a moment is written as the local day and time", () => {
  expect(when(at(2030, 0, 1, 9, 5))).toBe("2030-01-01 09:05");
  expect(when(at(2031, 10, 23, 23, 59))).toBe("2031-11-23 23:59");
});

test("WREV-05: a card says the name, the browser ID, the pairing date, the last use, the address and the web views", () => {
  const [card] = cards([browser()], { browser: "0c77e1d4", address: OWN.address });
  expect(card).toEqual({
    key: "5f2c91ab http://localhost:7280",
    id: "5f2c91ab",
    name: "Phone",
    own: false,
    connected: false,
    connection: "Not connected",
    paired: "2030-01-01 09:05",
    used: "2030-01-02 18:30",
    notifications: "Off",
    notified: false,
    address: "http://localhost:7280",
  });
});

test("WCMD-04: a card says whether its browser's notifications are on, off or not working, and only one that has them can be turned off", () => {
  const says = (rest: Partial<Browser>) => {
    const [{ notifications, notified }] = cards([browser(rest)], OWN);
    return [notifications, notified];
  };
  expect(says({ notifications: true, notifications_working: true })).toEqual(["On", true]);
  // Its push host is not sent to: they are on in the browser, and nothing arrives.
  expect(says({ notifications: true, notifications_working: false })).toEqual(["Not working", true]);
  expect(says({ notifications: false, notifications_working: false })).toEqual(["Off", false]);
  // What says that they work while they are off is off all the same.
  expect(says({ notifications: false, notifications_working: true })).toEqual(["Off", false]);
  // Its push service ended its subscription: they are off until it makes another.
  expect(says({ notifications: false, notifications_ended: true })).toEqual(["Off", false]);
  expect(says({ notifications: true, notifications_working: true, hide_names: true })).toEqual(["On", true]);
});

test("WREV-05: a connected browser says how many web views it has and since when, and is in use now", () => {
  const since = at(2030, 0, 3, 7, 0);
  const [one, two] = cards(
    [browser({ views: 1, since }), browser({ id: "0c77e1d4", views: 2, since })],
    OWN,
  );
  expect(one).toMatchObject({ connected: true, connection: "1 web view, since 2030-01-03 07:00", used: "Now" });
  expect(two).toMatchObject({ connected: true, connection: "2 web views, since 2030-01-03 07:00", used: "Now" });
  // A count without a moment says the count alone.
  expect(cards([browser({ views: 3, since: null })], OWN)[0].connection).toBe("3 web views");
});

test("WREV-05: the list marks this browser alone, by its browser ID at its address, in the order of pairing", () => {
  const listed = cards(
    [
      browser({ id: "0c77e1d4", name: "Laptop" }),
      browser({ name: "Laptop" }),
      browser({ address: "https://buildbox.example.net" }),
      browser({ id: "5f2c91ac" }),
    ],
    OWN,
  );
  expect(listed.map(({ own }) => own)).toEqual([false, true, false, false]);
  expect(listed.map(({ id }) => id)).toEqual(["0c77e1d4", "5f2c91ab", "5f2c91ab", "5f2c91ac"]);
  // Two that share a name, and one browser at two addresses, are each a card of their own.
  expect(new Set(listed.map(({ key }) => key)).size).toBe(4);
  expect(cards([], OWN)).toEqual([]);
});

test("a name that the web monitor told is cleaned again before it is shown", () => {
  const [card] = cards([browser({ name: " a\u001b[2Jb\u0085 " })], OWN);
  expect(card.name).toBe("a[2Jb");
  expect(cards([browser({ name: "x".repeat(200) })], OWN)[0].name).toBe("x".repeat(64));
});

test("the list says how many browsers are paired and how many are connected", () => {
  const some = cards([browser({ views: 1 }), browser({ id: "0c77e1d4" }), browser({ id: "1fe5bd18", views: 2 })], OWN);
  expect(summary(some)).toBe("3 paired browsers, 2 connected");
  expect(summary(cards([browser()], OWN))).toBe("1 paired browser, 0 connected");
  expect(summary([])).toBe("0 paired browsers, 0 connected");
});

test("an answer is told once, to the request that waits for it: what was done, or why not", () => {
  const answers = new Answers();
  answers.awaits(3, "The browser is now named Desk.");
  answers.awaits(4);
  const fine = { type: "result", error: null } as const;
  // Another request's answer says nothing here.
  expect(answers.answered({ ...fine, id: 2 })).toBeUndefined();
  expect(answers.answered({ ...fine, id: 3 })).toBe("The browser is now named Desk.");
  expect(answers.answered({ ...fine, id: 3 })).toBeUndefined();
  // Nor does a refusal of a request that is another part's, or of one that was answered.
  const refused = { type: "result", error: { code: "unavailable", text: "not saved" } } as const;
  expect(answers.answered({ ...refused, id: 9 })).toBeUndefined();
  expect(answers.answered({ ...refused, id: 3 })).toBeUndefined();
  // One that was done and has nothing to say.
  expect(answers.answered({ ...fine, id: 4 })).toBeUndefined();
});

test("a refusal is told in the page's words for its code, or in the web monitor's", () => {
  const answers = new Answers();
  const refused = (id: number, code: string, text: string | null) => {
    answers.awaits(id, "done");
    return answers.answered({ type: "result", id, error: { code, text } });
  };
  expect(refused(1, "gone", null)).toBe("That browser is no longer paired.");
  expect(refused(2, "full", null)).toBe("32 browsers are paired already. Revoke one before you pair another.");
  expect(refused(3, "invalid", "A name needs at least one character that can be shown.")).toBe(
    "A name needs at least one character that can be shown.",
  );
  expect(refused(4, "unavailable", "No browser is waiting for approval here.")).toBe(
    "No browser is waiting for approval here.",
  );
  expect(refused(5, "unavailable", null)).toBe("The web monitor could not do that.");
  // The page's words for a code stand, whatever text comes with it.
  expect(refused(6, "gone", "other words")).toBe("That browser is no longer paired.");
  expect(refused(6, "gone", null)).toBe("That browser is no longer paired.");
});
