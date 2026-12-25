// WREQ-13 and WPUSH-10 of the web monitor acceptance documents, in the
// page's logic: the one named exception of the page's policy, where the
// notification worker is registered and when, and what is left of it once
// notifications are off. Each expectation is written from those rows, from
// resolution #1014, items 9 and 23 to 25 with its flagged change, from
// resolution #927, items 5 and 34, and from ADR 0021.
import { expect, test } from "bun:test";
import { type Browser, Registering } from "../src/registering";

const HERE = "https://web.example.com";
const KEY = "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs";
const JSON_OF = { endpoint: "https://push.example.net/push/one", keys: { p256dh: "BA", auth: "cQ" } };

/** What the test's browser was asked, in order. */
type Did = unknown[];

/** A push manager that holds `held`, and makes a subscription that says `json` of itself. */
function push(did: Did, name: string, held: boolean, json: unknown = JSON_OF) {
  let has = held;
  const subscription = (which: string) => ({
    toJSON: () => json,
    unsubscribe() {
      did.push([name, "unsubscribe", which]);
      has = false;
      return Promise.resolve(true);
    },
  });
  return {
    getSubscription: () => Promise.resolve(has ? subscription("old") : null),
    subscribe(options: unknown) {
      did.push([name, "subscribe", options, has]);
      has = true;
      return Promise.resolve(subscription("new"));
    },
  };
}

/** A worker in `state`, which the test moves on. */
function worker(state: string, script = `${HERE}/notify/worker.js`) {
  const heard: (() => void)[] = [];
  const one = {
    scriptURL: script,
    state,
    addEventListener(type: string, hears: () => void) {
      if (type === "statechange") {
        heard.push(hears);
      }
    },
    becomes(next: string) {
      one.state = next;
      heard.forEach((hears) => hears());
    },
  };
  return one;
}

/** A registration at `scope` whose worker is `installing`, or `active`. */
function registration(did: Did, name: string, parts: { scope?: string; installing?: object; waiting?: object; active?: object; held?: boolean }) {
  return {
    scope: parts.scope ?? `${HERE}/notify/`,
    installing: parts.installing ?? null,
    waiting: parts.waiting ?? null,
    active: parts.active ?? null,
    pushManager: push(did, name, parts.held ?? false),
    unregister() {
      did.push([name, "unregister"]);
      return Promise.resolve(true);
    },
  };
}

/** A browser that registers `registered` and lists `listed`. */
function browser(did: Did, rest: Partial<Browser> & { registered?: unknown; listed?: unknown[] } = {}): Browser {
  return {
    address: HERE,
    notifies: true,
    pushes: true,
    push: undefined,
    types: undefined,
    workers: {
      controller: null,
      register(script: unknown, options: unknown) {
        did.push(["register", script, options]);
        return Promise.resolve(rest.registered as never);
      },
      getRegistrations: () => Promise.resolve((rest.listed ?? []) as never),
    },
    ...rest,
  };
}

/** Lets what waits for settled promises go on. */
const settled = async () => {
  for (let turn = 0; turn < 20; turn += 1) {
    await Promise.resolve();
  }
};

test("wui_09: a browser can show notifications where it has them, and a push manager with a worker or without", () => {
  const did: Did = [];
  expect(new Registering(browser(did)).able).toBe(true);
  // Without workers, only a browser that pushes to the page itself.
  expect(new Registering(browser(did, { workers: undefined })).able).toBe(false);
  expect(new Registering(browser(did, { workers: undefined, push: push(did, "page", false) })).able).toBe(true);
  expect(new Registering(browser(did, { workers: undefined, pushes: false, push: push(did, "page", false) })).able).toBe(true);
  // An iPhone that is not on the Home Screen has workers and no push manager.
  expect(new Registering(browser(did, { pushes: false })).able).toBe(false);
  expect(new Registering(browser(did, { notifies: false })).able).toBe(false);
  expect(new Registering(browser(did, { notifies: false, push: push(did, "page", false) })).able).toBe(false);
  expect(did).toEqual([]);
});

test("wreq_13: the one named exception gives the worker's fixed address whatever it is given, and is made once", async () => {
  const did: Did = [];
  const policies: { name: string; rules: { createScriptURL(given: string): string } }[] = [];
  const types = {
    createPolicy(name: string, rules: { createScriptURL(given: string): string }) {
      policies.push({ name, rules });
      return { createScriptURL: (given: string) => ({ trusted: rules.createScriptURL(given) }) };
    },
  };
  const active = worker("activated");
  const mine = new Registering(browser(did, { types, registered: registration(did, "own", { active }) }));
  expect(policies).toEqual([]);
  await mine.subscribe(KEY);
  await mine.subscribe(KEY);
  expect(policies.length).toBe(1);
  expect(policies[0].name).toBe("climon2-worker");
  for (const given of ["", "/notify/worker.js", "/assets/page.js", "https://evil.example.com/worker.js", "data:text/javascript,1", "//evil.example.com/x"]) {
    expect(policies[0].rules.createScriptURL(given), given).toBe("/notify/worker.js");
  }
  expect(Object.keys(policies[0].rules)).toEqual(["createScriptURL"]);
  // What is registered is what the exception made, at the worker's scope, and never from the browser's cache.
  const registers = did.filter((one) => (one as unknown[])[0] === "register");
  expect(registers).toEqual([
    ["register", { trusted: "/notify/worker.js" }, { scope: "/notify/", updateViaCache: "none" }],
    ["register", { trusted: "/notify/worker.js" }, { scope: "/notify/", updateViaCache: "none" }],
  ]);
});

test("wpush_10: a browser that needs a worker registers it, waits until it is active and subscribes through it", async () => {
  const did: Did = [];
  const installing = worker("installing");
  const own = registration(did, "own", { installing, held: true });
  const mine = new Registering(browser(did, { registered: own }));
  let made: unknown;
  void mine.subscribe(KEY).then((subscription) => {
    made = subscription;
  });
  await settled();
  // A browser without the policy's exceptions is given the address itself.
  expect(did).toEqual([["register", "/notify/worker.js", { scope: "/notify/", updateViaCache: "none" }]]);
  installing.becomes("installed");
  installing.becomes("activating");
  await settled();
  expect(did.length).toBe(1);
  installing.becomes("activated");
  await settled();
  // The subscription it had is ended first, and the new one is the user's to see.
  expect(did.slice(1)).toEqual([
    ["own", "unsubscribe", "old"],
    ["own", "subscribe", { userVisibleOnly: true, applicationServerKey: KEY }, false],
  ]);
  expect(made).toEqual({ endpoint: "https://push.example.net/push/one", key: "BA", secret: "cQ" });
});

test("wpush_10: a worker that is waiting or active already is the one that is used", async () => {
  for (const part of ["waiting", "active"] as const) {
    const did: Did = [];
    const one = worker(part === "active" ? "activated" : "installed");
    const mine = new Registering(browser(did, { registered: registration(did, "own", { [part]: one }) }));
    let made = false;
    void mine.subscribe(KEY).then(() => {
      made = true;
    });
    await settled();
    expect(made).toBe(part === "active");
    one.becomes("activated");
    await settled();
    expect(made).toBe(true);
  }
});

test("wpush_10: no subscription is made through a worker that never runs, or that is not the web monitor's own", async () => {
  const fails = async (registered: (did: Did) => unknown) => {
    const did: Did = [];
    const mine = new Registering(browser(did, { registered: registered(did) }));
    let failed = false;
    mine.subscribe(KEY).catch(() => {
      failed = true;
    });
    await settled();
    return { failed, did };
  };
  // The browser threw the worker away.
  const gone = worker("installing");
  const waited: Did = [];
  let thrown = false;
  new Registering(browser(waited, { registered: registration(waited, "own", { installing: gone }) }))
    .subscribe(KEY)
    .catch(() => {
      thrown = true;
    });
  await settled();
  expect(thrown).toBe(false);
  gone.becomes("redundant");
  await settled();
  expect(thrown).toBe(true);
  expect(waited.length).toBe(1);
  // It registered nothing that runs.
  expect((await fails((did) => registration(did, "own", {}))).failed).toBe(true);
  // What it registered is at another scope, or runs another script.
  const active = worker("activated");
  const elsewhere = await fails((did) => registration(did, "other", { scope: `${HERE}/`, active }));
  expect(elsewhere.failed).toBe(true);
  expect(elsewhere.did.length).toBe(1);
  const other = await fails((did) => registration(did, "other", { active: worker("activated", `${HERE}/sw.js`) }));
  expect(other.failed).toBe(true);
  expect(other.did.length).toBe(1);
  // The browser refused to register it.
  const did: Did = [];
  const refusing = browser(did);
  (refusing.workers as { register: unknown }).register = () => Promise.reject(new Error("no"));
  let failed = false;
  await new Registering(refusing).subscribe(KEY).catch(() => {
    failed = true;
  });
  expect(failed).toBe(true);
});

test("wpush_10: a browser that pushes to the page itself registers no worker", async () => {
  const did: Did = [];
  const mine = new Registering(browser(did, { push: push(did, "page", false) }));
  expect(await mine.subscribe(KEY)).toEqual({ endpoint: "https://push.example.net/push/one", key: "BA", secret: "cQ" });
  expect(did).toEqual([["page", "subscribe", { userVisibleOnly: true, applicationServerKey: KEY }, false]]);
});

test("wpush_10: a subscription that does not say where it is sent, or with which keys, is none", async () => {
  const whole = { endpoint: "https://push.example.net/push/one", keys: { p256dh: "BA", auth: "cQ" } };
  const not: unknown[] = [
    {},
    null,
    { ...whole, endpoint: undefined },
    { ...whole, endpoint: 7 },
    { ...whole, keys: undefined },
    { ...whole, keys: { p256dh: "BA" } },
    { ...whole, keys: { auth: "cQ" } },
    { ...whole, keys: { p256dh: 1, auth: "cQ" } },
    { ...whole, keys: { p256dh: "BA", auth: null } },
  ];
  for (const json of not) {
    const did: Did = [];
    const mine = new Registering(browser(did, { push: push(did, "page", false, json) }));
    let failed = false;
    await mine.subscribe(KEY).catch(() => {
      failed = true;
    });
    expect(failed, JSON.stringify(json)).toBe(true);
  }
  // What else a browser says of a subscription is not handed on.
  const did: Did = [];
  const more = { ...whole, expirationTime: null, keys: { ...whole.keys, more: "x" } };
  const mine = new Registering(browser(did, { push: push(did, "page", false, more) }));
  expect(await mine.subscribe(KEY)).toEqual({ endpoint: whole.endpoint, key: "BA", secret: "cQ" });
});

test("wpush_10: once notifications are off the browser keeps no subscription and no worker of the web monitor's", async () => {
  const did: Did = [];
  const active = worker("activated");
  const own = registration(did, "own", { active, held: true });
  const second = registration(did, "second", { active, held: false });
  // Another program's worker is not this one's to end: foreign.ts removes it at the page's start.
  const other = registration(did, "other", { scope: `${HERE}/`, active, held: true });
  const page = push(did, "page", true);
  await new Registering(browser(did, { listed: [own, other, second], push: page })).withdraw();
  expect(did).toEqual([
    ["page", "unsubscribe", "old"],
    ["own", "unsubscribe", "old"],
    ["own", "unregister"],
    ["second", "unregister"],
  ]);
});

test("wpush_10: what the browser refuses does not keep the rest", async () => {
  const did: Did = [];
  const active = worker("activated");
  const own = registration(did, "own", { active, held: true });
  own.pushManager.getSubscription = () => Promise.reject(new Error("no"));
  const second = registration(did, "second", { active, held: true });
  const page = push(did, "page", true);
  const held = await page.getSubscription();
  page.getSubscription = () => Promise.resolve({ ...held, unsubscribe: () => Promise.reject(new Error("no")) } as never);
  await new Registering(browser(did, { listed: [own, second], push: page })).withdraw();
  expect(did).toEqual([
    ["second", "unsubscribe", "old"],
    ["own", "unregister"],
    ["second", "unregister"],
  ]);
  // A worker with no push manager, as where the browser has no notifications, is unregistered all the same.
  did.length = 0;
  const bare = registration(did, "bare", { active, held: true });
  (bare as { pushManager?: unknown }).pushManager = undefined;
  await new Registering(browser(did, { listed: [bare] })).withdraw();
  expect(did).toEqual([["bare", "unregister"]]);
  // A browser with no workers, and one that does not list them, has none to end.
  did.length = 0;
  await new Registering(browser(did, { workers: undefined })).withdraw();
  const unlisted = browser(did);
  (unlisted.workers as { getRegistrations: unknown }).getRegistrations = () => Promise.reject(new Error("no"));
  await new Registering(unlisted).withdraw();
  expect(did).toEqual([]);
});
