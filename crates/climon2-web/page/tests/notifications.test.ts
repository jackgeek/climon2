// WUI-09 and WPUSH-10 of the web monitor acceptance documents, in the
// page's logic: what the notification switches of Settings show, and how a
// browser's notifications are turned on and off. Each expectation is
// written from those rows, from resolution #927, items 21 to 25, from
// resolution #1139, item 7, and from the web view protocol's pages for
// `setup`, `browsers`, `notifications_key`, `notifications_on`,
// `notifications_off` and `notifications_hide_names`.
import { expect, test } from "bun:test";
import type { Browser, Result } from "../src/messages";
import { type Around, Notifications, OFF, type Permission, REFUSED, type Subscription, UNABLE } from "../src/notifications";

const OWN = { browser: "5f2c91ab", address: "http://localhost:7280" };
const SUBSCRIPTION: Subscription = { endpoint: "https://push.example.net/push/one", key: "BA", secret: "cQ" };
const KEY = "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs";

function browser(rest: Partial<Browser> = {}): Browser {
  return {
    id: OWN.browser,
    name: "Phone",
    address: OWN.address,
    paired: 1,
    last_used: 1,
    views: 1,
    since: 1,
    notifications: false,
    notifications_working: false,
    notifications_ended: false,
    hide_names: false,
    ...rest,
  };
}

/** A promise that the test settles. */
function later<Value>() {
  let resolve!: (value: Value) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<Value>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

/** Lets what waits for a settled promise go on. */
const settled = () => new Promise<void>((resolve) => queueMicrotask(() => queueMicrotask(() => queueMicrotask(resolve))));

/** The switches of a browser that the test plays, and what they did to it, in order. */
function made(rest: Partial<Around> = {}) {
  const did: unknown[] = [];
  const browser = {
    permission: "default" as Permission,
    asked: later<Permission>(),
    subscribed: later<Subscription>(),
  };
  let id = 0;
  const around: Around = {
    able: true,
    permission: () => browser.permission,
    ask() {
      did.push("ask");
      return browser.asked.promise;
    },
    subscribe(key) {
      did.push(["subscribe", key]);
      return browser.subscribed.promise;
    },
    withdraw() {
      did.push("withdraw");
      return Promise.resolve();
    },
    make(type, fields) {
      id += 1;
      did.push([type, fields, id]);
      return id;
    },
    say: (text) => did.push(["say", text]),
    changed: () => did.push("changed"),
    ...rest,
  };
  const switches = new Notifications(around);
  /** What it did since this was last asked, without the redraws. */
  const done = () => did.splice(0).filter((one) => one !== "changed");
  /** How often it had the panel drawn since this was last asked. */
  const drew = () => did.splice(0).filter((one) => one === "changed").length;
  return { switches, browser, did, done, drew };
}

/** Switches that were told that notifications are offered and that this browser's are `on`, on a connection that is there. */
function told(on = false, hide = false, rest: Partial<Around> = {}) {
  const mine = made(rest);
  mine.switches.offers({ notifications: true });
  mine.switches.loses(false);
  mine.switches.lists([browser({ notifications: on, hide_names: hide })], OWN);
  mine.did.length = 0;
  return mine;
}

const ok = (id: number): Result => ({ type: "result", id, error: null });
const refused = (id: number, code: string, text: string | null): Result => ({ type: "result", id, error: { code, text } });

/** Brings `mine` to where its subscription was handed over: the request's number is 2. */
async function handed(mine: ReturnType<typeof made>): Promise<void> {
  mine.switches.turns(true);
  mine.browser.asked.resolve("granted");
  await settled();
  mine.switches.answered({ ...ok(1), key: KEY } as Result);
  mine.browser.subscribed.resolve(SUBSCRIPTION);
  await settled();
}

test("wui_09: before the web monitor said anything the tab is empty", () => {
  const { switches, did } = made();
  expect(switches.drawn).toEqual({
    says: "",
    switches: false,
    on: false,
    hide: false,
    free: false,
    hides: false,
    preview: { title: "The session's name", body: "Needs attention" },
  });
  switches.offers(undefined);
  expect(switches.drawn.says).toBe("");
  expect(switches.drawn.switches).toBe(false);
  expect(did).toEqual(["changed"]);
});

test("wui_09: one message takes the place of the switches when the serving machine offers none, and when the browser has none", () => {
  const off = made();
  off.switches.offers({ notifications: false });
  expect(off.drew()).toBe(1);
  expect(off.switches.drawn.says).toBe("Notifications are off on the serving machine.");
  expect(OFF).toBe(off.switches.drawn.says);
  expect(off.switches.drawn.switches).toBe(false);

  // The serving machine's setting comes first: a browser without notifications is told of it too.
  const both = made({ able: false });
  both.switches.offers({ notifications: false });
  expect(both.switches.drawn.says).toBe(OFF);

  const unable = made({ able: false, permission: () => "denied" });
  unable.switches.offers({ notifications: true });
  expect(unable.switches.drawn.says).toBe(
    "This browser cannot show notifications here. On an iPhone or iPad, add climon2 to the Home Screen and open it from there.",
  );
  expect(UNABLE).toBe(unable.switches.drawn.says);
  expect(unable.switches.drawn.switches).toBe(false);
});

test("wui_09: a browser that refuses the permission says so after the switches", () => {
  const mine = told();
  expect(mine.switches.drawn).toMatchObject({ says: "", switches: true });
  mine.browser.permission = "denied";
  expect(mine.switches.drawn).toMatchObject({
    says: "This browser does not allow notifications from this address. Allow them in the browser's settings, then turn them on here.",
    switches: true,
  });
  expect(REFUSED).toBe(mine.switches.drawn.says);
  mine.browser.permission = "granted";
  expect(mine.switches.drawn.says).toBe("");
});

test("wui_09: the switches show what the web monitor told of this browser, at its address, and of no other", () => {
  const mine = made();
  mine.switches.offers({ notifications: true });
  mine.switches.loses(false);
  expect(mine.switches.drawn).toMatchObject({ switches: true, on: false, free: false, hides: false });
  const others = [
    browser({ id: "77aa01bc", notifications: true, hide_names: true }),
    browser({ address: "https://box.example", notifications: true, hide_names: true }),
  ];
  mine.switches.lists(others, OWN);
  expect(mine.switches.drawn).toMatchObject({ on: false, hide: false, free: false, hides: false });
  mine.switches.lists([...others, browser({ notifications: true })], OWN);
  expect(mine.switches.drawn).toMatchObject({ on: true, hide: false, free: true, hides: true });
  expect(mine.switches.drawn.preview).toEqual({ title: "The session's name", body: "Needs attention" });
  mine.switches.lists([browser({ notifications: true, hide_names: true }), ...others], OWN);
  expect(mine.switches.drawn).toMatchObject({ on: true, hide: true, free: true, hides: true });
  expect(mine.switches.drawn.preview).toEqual({ title: "climon2", body: "A session needs attention" });
  mine.switches.lists([browser()], OWN);
  expect(mine.switches.drawn).toMatchObject({ on: false, hide: false, free: true, hides: false });
  // Only a browser whose notifications are on hides names.
  mine.switches.lists([browser({ hide_names: true })], OWN);
  expect(mine.switches.drawn).toMatchObject({ on: false, hide: false, hides: false });
  expect(mine.drew()).toBe(7);
});

test("wpush_10: a browser that the web monitor says has notifications off keeps no worker and no subscription", () => {
  const mine = made();
  mine.switches.offers({ notifications: true });
  mine.switches.loses(false);
  // The first time it is told, whatever the browser kept from before.
  mine.switches.lists([browser()], OWN);
  expect(mine.done()).toEqual(["withdraw"]);
  // It is not asked again while nothing changed.
  mine.switches.lists([browser()], OWN);
  expect(mine.done()).toEqual([]);
  mine.switches.lists([browser({ notifications: true })], OWN);
  expect(mine.done()).toEqual([]);
  // Another browser, or the serving machine, turned them off.
  mine.switches.lists([browser()], OWN);
  expect(mine.done()).toEqual(["withdraw"]);
  // A browser that is not listed is not known to have them off.
  const unlisted = made();
  unlisted.switches.lists([], OWN);
  expect(unlisted.done()).toEqual([]);
});

test("wpush_10: notifications are turned on by the permission, the key, the subscription and its handing over, in that order", async () => {
  const mine = told();
  mine.switches.turns(true);
  // The browser is asked in the press itself.
  expect(mine.did).toEqual(["ask", "changed"]);
  expect(mine.switches.drawn).toMatchObject({ on: false, free: false, hides: false });
  mine.browser.asked.resolve("granted");
  await settled();
  expect(mine.done()).toEqual(["ask", ["notifications_key", {}, 1]]);
  expect(mine.switches.drawn.free).toBe(false);

  // Another request's answer is not this one's.
  mine.switches.answered({ ...ok(7), key: KEY } as Result);
  expect(mine.done()).toEqual([]);
  mine.switches.answered({ ...ok(1), key: KEY } as Result);
  expect(mine.done()).toEqual([["subscribe", KEY]]);
  // An answer that comes again does nothing.
  mine.switches.answered({ ...ok(1), key: KEY } as Result);
  expect(mine.done()).toEqual([]);
  expect(mine.switches.drawn.free).toBe(false);

  mine.browser.subscribed.resolve(SUBSCRIPTION);
  await settled();
  // The user turned them on: this is no renewal.
  expect(mine.done()).toEqual([["notifications_on", { ...SUBSCRIPTION, renewal: false }, 2]]);
  expect(mine.switches.drawn).toMatchObject({ on: false, free: false });

  mine.switches.answered(ok(2));
  expect(mine.did).toEqual(["changed"]);
  expect(mine.switches.drawn).toMatchObject({ on: true, hide: false, free: true, hides: true, says: "" });
  // The web monitor then tells it so, and nothing is withdrawn.
  mine.switches.lists([browser({ notifications: true })], OWN);
  expect(mine.done()).toEqual([]);
});

test("wui_09: a permission that is not granted ends it, and nothing is asked of the web monitor", async () => {
  for (const answer of ["denied", "default"] as const) {
    const mine = told();
    mine.switches.turns(true);
    mine.browser.asked.resolve(answer);
    await settled();
    expect(mine.did).toEqual(["ask", "changed", "changed"]);
    expect(mine.switches.drawn).toMatchObject({ on: false, free: true });
  }
  // A browser that fails to ask has not allowed it.
  const failed = told();
  failed.switches.turns(true);
  failed.browser.asked.reject(new Error("no"));
  await settled();
  expect(failed.done()).toEqual(["ask"]);
  expect(failed.switches.drawn.free).toBe(true);
  const threw = told(false, false, {
    ask() {
      throw new Error("no");
    },
  });
  threw.switches.turns(true);
  await settled();
  expect(threw.done()).toEqual([]);
  expect(threw.switches.drawn.free).toBe(true);
});

test("wpush_10: a key that is refused ends it, and the browser is not asked to subscribe", async () => {
  const cases: [Result, string][] = [
    [refused(1, "unavailable", "Notifications are turned off on the serving machine."), "Notifications are turned off on the serving machine."],
    [refused(1, "unavailable", null), "The web monitor could not do that."],
  ];
  for (const [result, says] of cases) {
    const mine = told();
    mine.switches.turns(true);
    mine.browser.asked.resolve("granted");
    await settled();
    mine.done();
    mine.switches.answered(result);
    expect(mine.did).toEqual([["say", says], "changed"]);
    expect(mine.switches.drawn).toMatchObject({ on: false, free: true });
  }
});

test("wpush_10: a browser that does not subscribe ends it, and keeps no worker", async () => {
  const mine = told();
  mine.switches.turns(true);
  mine.browser.asked.resolve("granted");
  await settled();
  mine.switches.answered({ ...ok(1), key: KEY } as Result);
  mine.did.length = 0;
  mine.browser.subscribed.reject(new Error("no"));
  expect(mine.switches.drawn.free).toBe(false);
  await settled();
  expect(mine.did).toEqual(["withdraw", ["say", "This browser could not subscribe to notifications."], "changed"]);
  expect(mine.switches.drawn).toMatchObject({ on: false, free: true });

  // An answer without a key is no key to subscribe with: the browser is not asked.
  const unkeyed = told();
  unkeyed.switches.turns(true);
  unkeyed.browser.asked.resolve("granted");
  await settled();
  unkeyed.did.length = 0;
  unkeyed.switches.answered(ok(1));
  expect(unkeyed.did).toEqual([["say", "The web monitor could not do that."], "changed"]);
  expect(unkeyed.switches.drawn).toMatchObject({ on: false, free: true });

  const threw = told(false, false, {
    subscribe() {
      throw new Error("no");
    },
  });
  threw.switches.turns(true);
  threw.browser.asked.resolve("granted");
  await settled();
  threw.switches.answered({ ...ok(1), key: KEY } as Result);
  await settled();
  expect(threw.done().slice(2)).toEqual(["withdraw", ["say", "This browser could not subscribe to notifications."]]);
});

test("wpush_10: a subscription that the web monitor refuses is ended, and the worker goes", async () => {
  const cases: [Result, string][] = [
    [
      refused(2, "push_host", null),
      "Notifications cannot be turned on in this browser. Run c2 web status on the serving machine to see why.",
    ],
    // The web monitor names no host to a web view, whatever it says.
    [
      refused(2, "push_host", "push.example.net"),
      "Notifications cannot be turned on in this browser. Run c2 web status on the serving machine to see why.",
    ],
    [refused(2, "unavailable", "The subscription could not be saved."), "The subscription could not be saved."],
  ];
  for (const [result, says] of cases) {
    const mine = told();
    await handed(mine);
    mine.done();
    mine.switches.answered(result);
    expect(mine.did).toEqual(["withdraw", ["say", says], "changed"]);
    expect(mine.switches.drawn).toMatchObject({ on: false, free: true });
  }
});

/** A browser whose subscription the push service ended, as the web monitor tells it. */
const ENDED = browser({ notifications_ended: true });

/** Switches of a browser that allows notifications, told on a connection that is there that its subscription ended. */
function ended(rest: Partial<Around> = {}) {
  const mine = made(rest);
  mine.browser.permission = "granted";
  mine.switches.offers({ notifications: true });
  mine.switches.loses(false);
  mine.switches.lists([ENDED], OWN);
  return mine;
}

test("wpush_06: a browser whose subscription the push service ended subscribes again when it opens, and its user is asked and told nothing", async () => {
  const mine = ended();
  // The permission is there, so nobody is asked for it. What the browser kept is not withdrawn beside it.
  expect(mine.done()).toEqual([["notifications_key", {}, 1]]);
  expect(mine.switches.drawn).toMatchObject({ on: false, free: false });
  mine.switches.lists([ENDED], OWN);
  mine.switches.answered({ ...ok(1), key: KEY } as Result);
  mine.browser.subscribed.resolve(SUBSCRIPTION);
  await settled();
  expect(mine.done()).toEqual([
    ["subscribe", KEY],
    // A renewal, which the web monitor answers with no test notification.
    ["notifications_on", { ...SUBSCRIPTION, renewal: true }, 2],
  ]);
  mine.switches.answered(ok(2));
  expect(mine.done()).toEqual([]);
  expect(mine.switches.drawn).toMatchObject({ on: true, free: true });

  // Ended again on the same connection: once is enough, and the browser keeps nothing.
  mine.switches.lists([browser({ notifications: true })], OWN);
  mine.switches.lists([ENDED], OWN);
  expect(mine.done()).toEqual(["withdraw"]);
  // The next connection tries again.
  mine.switches.loses(true);
  expect(mine.done()).toEqual([]);
  mine.switches.loses(false);
  expect(mine.done()).toEqual([["notifications_key", {}, 3]]);
});

test("wpush_06: a browser that is told before its connection is there subscribes again once it is", () => {
  const mine = made();
  mine.browser.permission = "granted";
  mine.switches.offers({ notifications: true });
  mine.switches.lists([ENDED], OWN);
  // What it kept is not withdrawn: another subscription is to come.
  expect(mine.done()).toEqual([]);
  mine.switches.loses(false);
  expect(mine.done()).toEqual([["notifications_key", {}, 1]]);
});

test("wpush_06: a page that is open when its subscription ends subscribes again too", () => {
  const mine = told(true);
  mine.browser.permission = "granted";
  mine.switches.lists([ENDED], OWN);
  expect(mine.done()).toEqual([["notifications_key", {}, 1]]);
});

test("wpush_06: a subscription is made again only where the user allows it and the web monitor offers it", () => {
  for (const permission of ["default", "denied"] as const) {
    const mine = made();
    mine.browser.permission = permission;
    mine.switches.offers({ notifications: true });
    mine.switches.loses(false);
    mine.switches.lists([ENDED], OWN);
    // The user is not asked, for they pressed nothing.
    expect(mine.done()).toEqual(["withdraw"]);
    expect(mine.switches.drawn).toMatchObject({ on: false, free: true });
  }
  expect(ended({ able: false }).done()).toEqual(["withdraw"]);
  const none = made();
  none.browser.permission = "granted";
  none.switches.offers({ notifications: false });
  none.switches.loses(false);
  none.switches.lists([ENDED], OWN);
  expect(none.done()).toEqual(["withdraw"]);
  // One that is off because its user turned it off stays off.
  const off = made();
  off.browser.permission = "granted";
  off.switches.offers({ notifications: true });
  off.switches.loses(false);
  off.switches.lists([browser()], OWN);
  expect(off.done()).toEqual(["withdraw"]);
});

test("wpush_06: a subscription that cannot be made again leaves notifications off, and nothing is said", async () => {
  const refuses = ended();
  refuses.done();
  refuses.switches.answered(refused(1, "unavailable", "It cannot."));
  expect(refuses.done()).toEqual(["withdraw"]);
  expect(refuses.switches.drawn).toMatchObject({ on: false, free: true });
  refuses.switches.lists([ENDED], OWN);
  expect(refuses.done()).toEqual([]);

  const unmade = ended();
  unmade.switches.answered({ ...ok(1), key: KEY } as Result);
  unmade.done();
  unmade.browser.subscribed.reject(new Error("no"));
  await settled();
  expect(unmade.done()).toEqual(["withdraw"]);

  const host = ended();
  host.switches.answered({ ...ok(1), key: KEY } as Result);
  host.browser.subscribed.resolve(SUBSCRIPTION);
  await settled();
  host.done();
  host.switches.answered(refused(2, "push_host", null));
  expect(host.done()).toEqual(["withdraw"]);
  // Its user turns them on as ever, and is told what comes of it.
  host.switches.turns(true);
  expect(host.done()).toEqual(["ask"]);
});

test("wpush_06: a user who turns them on where the subscription ended is renewing nothing", async () => {
  const mine = made();
  // Nothing is made again by itself where the user was not asked yet.
  mine.browser.permission = "default";
  mine.switches.offers({ notifications: true });
  mine.switches.loses(false);
  mine.switches.lists([ENDED], OWN);
  await handed(mine);
  expect(mine.done()).toContainEqual(["notifications_on", { ...SUBSCRIPTION, renewal: false }, 2]);
});

test("wpush_10: turning them off asks the web monitor, and then the browser keeps no worker and no subscription", () => {
  const mine = told(true, true);
  mine.switches.turns(false);
  expect(mine.did).toEqual([["notifications_off", {}, 1], "changed"]);
  expect(mine.switches.drawn).toMatchObject({ on: true, free: false, hides: false });
  mine.did.length = 0;
  mine.switches.answered(ok(1));
  expect(mine.did).toEqual(["withdraw", "changed"]);
  expect(mine.switches.drawn).toMatchObject({ on: false, hide: false, free: true, hides: false });
  // The web monitor then tells it so: the browser was asked already.
  mine.did.length = 0;
  mine.switches.lists([browser()], OWN);
  expect(mine.done()).toEqual([]);

  const kept = told(true);
  kept.switches.turns(false);
  kept.did.length = 0;
  kept.switches.answered(refused(1, "unavailable", "It could not be saved."));
  expect(kept.did).toEqual([["say", "It could not be saved."], "changed"]);
  expect(kept.switches.drawn).toMatchObject({ on: true, free: true });
});

test("wui_09: session names are hidden and shown only while notifications are on", () => {
  const mine = told(true);
  mine.switches.hides(true);
  expect(mine.did).toEqual([["notifications_hide_names", { hide: true }, 1], "changed"]);
  expect(mine.switches.drawn).toMatchObject({ on: true, hide: false, free: false, hides: false });
  mine.did.length = 0;
  mine.switches.answered(ok(1));
  expect(mine.did).toEqual(["changed"]);
  expect(mine.switches.drawn).toMatchObject({ on: true, hide: true, free: true, hides: true });
  mine.switches.hides(false);
  mine.switches.answered(refused(2, "unavailable", "Notifications are not on in this browser."));
  expect(mine.done()).toEqual([
    ["notifications_hide_names", { hide: false }, 2],
    ["say", "Notifications are not on in this browser."],
  ]);
  expect(mine.switches.drawn).toMatchObject({ on: true, hide: true, free: true });
  mine.switches.hides(false);
  mine.switches.answered(ok(3));
  expect(mine.switches.drawn).toMatchObject({ on: true, hide: false });

  const off = told(false);
  off.switches.hides(true);
  expect(off.did).toEqual([]);
});

test("wui_09: nothing is asked while a change is under way, without a connection, or where there are no switches", async () => {
  const busy = told(true);
  busy.switches.turns(false);
  busy.did.length = 0;
  busy.switches.turns(true);
  busy.switches.turns(false);
  busy.switches.hides(true);
  expect(busy.did).toEqual([]);

  // A switch that is where its user wants it asks nothing.
  const same = told(true);
  same.switches.turns(true);
  expect(same.did).toEqual([]);
  const still = told(false);
  still.switches.turns(false);
  expect(still.did).toEqual([]);

  for (const lost of [told(true), told(false)]) {
    lost.switches.loses(true);
    lost.did.length = 0;
    expect(lost.switches.drawn).toMatchObject({ free: false, hides: false });
    lost.switches.turns(true);
    lost.switches.turns(false);
    lost.switches.hides(true);
    expect(lost.did).toEqual([]);
    lost.switches.loses(false);
    expect(lost.switches.drawn.free).toBe(true);
  }

  // The switches are not there, so nothing turns them.
  for (const rest of [{ able: false }, {}]) {
    const none = told(true, false, rest);
    if (rest.able === undefined) {
      none.switches.offers({ notifications: false });
    }
    none.did.length = 0;
    expect(none.switches.drawn.switches).toBe(false);
    none.switches.turns(false);
    none.switches.hides(true);
    expect(none.did).toEqual([]);
  }
  // Nor before the page was told that its connection is there.
  const unconnected = made();
  unconnected.switches.offers({ notifications: true });
  unconnected.switches.lists([browser({ notifications: true })], OWN);
  unconnected.did.length = 0;
  expect(unconnected.switches.drawn).toMatchObject({ switches: true, on: true, free: false, hides: false });
  unconnected.switches.turns(false);
  expect(unconnected.did).toEqual([]);
  // Nor before the web monitor told of this browser.
  const untold = made();
  untold.switches.offers({ notifications: true });
  untold.switches.loses(false);
  untold.did.length = 0;
  untold.switches.turns(true);
  expect(untold.did).toEqual([]);
});

test("wpush_10: a lost connection ends what was under way, and a subscription that was made meanwhile is ended", async () => {
  // While the browser asks its user.
  const asking = told();
  asking.switches.turns(true);
  asking.switches.loses(true);
  asking.switches.loses(false);
  asking.did.length = 0;
  asking.browser.asked.resolve("granted");
  await settled();
  expect(asking.did).toEqual([]);
  expect(asking.switches.drawn.free).toBe(true);

  // While the web monitor is asked for its key: the answer is another connection's.
  const keyed = told();
  keyed.switches.turns(true);
  keyed.browser.asked.resolve("granted");
  await settled();
  keyed.switches.loses(true);
  keyed.switches.loses(false);
  keyed.did.length = 0;
  keyed.switches.answered({ ...ok(1), key: KEY } as Result);
  expect(keyed.did).toEqual([]);

  // While the browser subscribes: what it made, or began, is taken back.
  for (const settle of ["resolve", "reject"] as const) {
    const subscribing = told();
    subscribing.switches.turns(true);
    subscribing.browser.asked.resolve("granted");
    await settled();
    subscribing.switches.answered({ ...ok(1), key: KEY } as Result);
    subscribing.switches.loses(true);
    subscribing.switches.loses(false);
    subscribing.did.length = 0;
    if (settle === "resolve") {
      subscribing.browser.subscribed.resolve(SUBSCRIPTION);
    } else {
      subscribing.browser.subscribed.reject(new Error("no"));
    }
    await settled();
    expect(subscribing.did).toEqual(["withdraw"]);
    expect(subscribing.switches.drawn).toMatchObject({ on: false, free: true });
  }

  // While it is handed over: the web monitor tells how it stands on the next connection.
  const handing = told();
  await handed(handing);
  handing.switches.loses(true);
  handing.did.length = 0;
  handing.switches.answered(ok(2));
  expect(handing.did).toEqual([]);
  expect(handing.switches.drawn.on).toBe(false);
});

test("emptied: a web view that is closed knows nothing of notifications any more", () => {
  const mine = told(true, true);
  mine.switches.turns(false);
  mine.did.length = 0;
  mine.switches.close();
  expect(mine.did).toEqual(["changed"]);
  expect(mine.switches.drawn).toEqual({
    says: "",
    switches: false,
    on: false,
    hide: false,
    free: false,
    hides: false,
    preview: { title: "The session's name", body: "Needs attention" },
  });
  mine.switches.answered(ok(1));
  expect(mine.did).toEqual(["changed"]);
  // What it is told next is the first it knows, and it has no connection until it is told of one.
  mine.switches.offers({ notifications: true });
  mine.switches.lists([browser({ notifications: true })], OWN);
  expect(mine.switches.drawn).toMatchObject({ switches: true, on: true, free: false });
  mine.switches.loses(false);
  expect(mine.switches.drawn.free).toBe(true);
});
