// Notifications in a browser (#1424; WUI-09, WPUSH-09, WPUSH-10 and
// WREQ-13; threat model, THR-16): the switches of Settings and the one
// message that takes their place or follows them, the notification worker,
// and what a tap on a notification brings.
//
// No test here asks a real push service, or any host but this computer.
// The browser's push service is stood in for by a script of the test's
// (`standIn`): the browser's own `subscribe` is never called, and what
// stands in gives a subscription whose address is at a host that is
// reserved for examples and that the web monitor does not send to. So:
//
// - What is real in every browser: the page, its policy, the registration
//   of the worker through the policy's one exception, the worker's start,
//   and its removal. The Firefox of these tests gives a page a push
//   manager of its own, so the page needs no worker there: the stand-in
//   hides it, so that the worker's path is run in Firefox too, and gives
//   one to every browser for the test of the path without a worker.
// - What is real in Chromium alone: a message that is delivered to the
//   worker, by the browser's own developer tools, and what the worker
//   then asks its browser to show. The browser of these tests shows no
//   notification at all, so what the worker asks for is recorded in the
//   place of the browser's own answer (`records`).
// - What no test here does: a push service that takes a subscription and
//   delivers a message, a notification that a device shows or replaces,
//   and a tap by a finger on one. A tap is played to the worker as the
//   event that the browser gives it. The web monitor's side of a tap is
//   held with a real web monitor at the Web layer
//   (`tests/web_notifications.rs`).
import type { BrowserContext, Page, Worker } from "@playwright/test";
import { choose, shows } from "../drawn";
import { PREFERENCES, SETUP, asked, fed, row, sessions, tell } from "../fed";
import type { Used } from "../blanket";
import { type Clocks, expect, test } from "../harness";
import { cards, facts, settings } from "../paired";
import { ASK_EVERY, approve, checkNumber, enterCode, pair, shownCode, signedIn } from "../pairing";
import { PHONE } from "../phone";
import { POLICY, keepViolations, violations } from "../policy";
import { Program } from "../program";
import type { WebMonitor } from "../web-monitor";

declare global {
  /** What the stand-in for the browser's push service was asked, in order. */
  var pushed: { did: string; options?: unknown; registered?: string[]; controlled?: boolean }[];
  /** What the page was sent by a worker, in order. */
  var heard: unknown[];
  /** In the worker: what it asked its browser to show and to open, in order. */
  var did: unknown[];
}

/** The subscription that the stand-in makes. Its host is reserved for examples: nothing is ever sent there. */
const SUBSCRIPTION = {
  endpoint: "https://push.example.net/push/stand-in",
  keys: { p256dh: "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs", auth: "cQ7cSmWxtJvqHvlOxpDdAg" },
};

/** The key that a fed page is given to subscribe with: the protocol's own example. */
const KEY = "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs";

const REFUSED =
  "This browser does not allow notifications from this address. Allow them in the browser's settings, then turn them on here.";
const UNABLE =
  "This browser cannot show notifications here. On an iPhone or iPad, add climon2 to the Home Screen and open it from there.";
const OFF = "Notifications are off on the serving machine.";
const HOST = "Notifications cannot be turned on in this browser. Run c2 web status on the serving machine to see why.";

/**
 * Stands in for the push service of the browser of `page`, from its next
 * load on: every worker's push manager is the test's, which asks nobody
 * and gives `SUBSCRIPTION`. With `permission`, the browser's permission
 * for notifications is stood in for too: it is `default` until the page
 * asks, and what is given here from then on. Without it the permission is
 * the browser's own. A `declared` browser gives the page that push manager
 * itself, as one that shows a declared notification with no worker; any
 * other gives the page none.
 */
async function standIn(page: Page, permission?: "granted" | "denied", declared = false): Promise<void> {
  await page.addInitScript(
    ({ subscription, permission, declared }) => {
      globalThis.pushed = [];
      let held: object | null = null;
      const made = {
        endpoint: subscription.endpoint,
        toJSON: () => subscription,
        unsubscribe() {
          pushed.push({ did: "unsubscribe" });
          held = null;
          return Promise.resolve(true);
        },
      };
      const manager = {
        getSubscription: () => Promise.resolve(held),
        async subscribe(options: unknown) {
          // What the browser has registered at the moment it is asked to subscribe.
          const registrations = await navigator.serviceWorker.getRegistrations();
          const registered = registrations.map(({ scope, active }) => `${scope} ${active?.scriptURL} ${active?.state}`);
          pushed.push({ did: "subscribe", options, registered, controlled: navigator.serviceWorker.controller !== null });
          held = made;
          return made;
        },
      };
      Object.defineProperty(ServiceWorkerRegistration.prototype, "pushManager", { get: () => manager });
      // The browser's own push manager for pages is never asked either.
      if (declared || "pushManager" in globalThis) {
        Object.defineProperty(globalThis, "pushManager", { value: declared ? manager : undefined, configurable: true });
      }
      const all = globalThis as Record<string, unknown>;
      all.PushManager ??= class {};
      if (permission) {
        let stands = "default";
        const stood = {
          get permission() {
            return stands;
          },
          requestPermission() {
            stands = permission;
            return Promise.resolve(stands);
          },
        };
        Object.defineProperty(globalThis, "Notification", { value: stood, configurable: true });
      }
    },
    { subscription: SUBSCRIPTION, permission, declared },
  );
}

/** The tab Notifications of Settings, and what it holds. */
function tab(page: Page) {
  const pane = page.getByRole("tabpanel", { name: "Notifications", exact: true });
  return {
    pane,
    on: pane.getByRole("switch", { name: "Notifications in this browser" }),
    hide: pane.getByRole("switch", { name: "Hide session names in notifications" }),
    says: pane.getByRole("status"),
    preview: pane.getByRole("group", { name: "What a notification says:" }),
  };
}

/** The scope and the script of each worker that the browser of `page` has registered at its address. */
function registered(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const registrations = await navigator.serviceWorker.getRegistrations();
    return registrations.map((one) => `${one.scope} ${(one.installing ?? one.waiting ?? one.active)?.scriptURL}`);
  });
}

/** The row of this browser, as a fed page is told it: with `ended`, its push service ended its subscription. */
function browsers(notifications: boolean, hide = false, ended = false): object {
  const own = { id: SETUP.browser, name: "Phone", address: SETUP.address, paired: 1_890_000_000, last_used: 1_890_000_000, views: 1, since: 1_890_000_000 };
  return { type: "browsers", browsers: [{ ...own, notifications, notifications_working: notifications, notifications_ended: ended, hide_names: hide }], passkeys: [] };
}

/** A web view that shows the session `alpha`, of a browser whose notifications are `on`. */
const live = (on: boolean, hide = false) => [
  PREFERENCES,
  sessions([row("alpha", { title: "alpha" }), row("beta", { title: "beta" })]),
  { type: "selection", session: "alpha", view: "live", control: "controlling", message: null, older_omitted: false },
  browsers(on, hide),
];

/** The origin of `web`, as a page names it. */
const origin = (web: WebMonitor) => new URL(web.address).origin;

/** The number of the last request of `type` that the fed page sent, once it has sent `count` of them. */
async function request(page: Page, type: string, count = 1): Promise<number> {
  await expect.poll(async () => (await asked(page, type)).length).toBe(count);
  return (await asked(page, type))[count - 1].id as number;
}

/**
 * Turns the notifications of the fed `page` on, as its user does and as
 * the web monitor answers: the switch is pressed, the key is given, the
 * browser subscribes at the stand-in, and the subscription is taken.
 */
async function turnsOn(page: Page): Promise<void> {
  const { on } = tab(page);
  await on.click();
  const key = await request(page, "notifications_key");
  await tell(page, [{ type: "result", id: key, error: null, key: KEY }]);
  const taken = await request(page, "notifications_on");
  await tell(page, [{ type: "result", id: taken, error: null }, browsers(true)]);
  await expect(on).toHaveAttribute("aria-checked", "true");
}

for (const offered of [true, false]) {
  test.describe(`web.notifications.enabled = ${offered}`, () => {
    test.use({ settings: [`web.notifications.enabled = ${offered}`] });

    test(`WUI-09: the tab Notifications holds the switches, or the one message that takes their place: ${offered ? "offered" : "not offered"} @all`, async ({ page, web, clocks, used }) => {
      await standIn(page, "granted");
      await pair(page, web, clocks, used);
      await settings(page, "Notifications");
      const { pane, on, hide, says, preview } = tab(page);
      if (!offered) {
        // One message, and no switch that does nothing.
        await expect(pane).toHaveText(OFF, { useInnerText: true });
        await expect(pane.getByRole("switch")).toHaveCount(0);
        await expect(preview).toBeHidden();
        return;
      }
      // The real web monitor told that this browser's notifications are off.
      await expect(on).toHaveAttribute("aria-checked", "false");
      await expect(on).toHaveAttribute("aria-disabled", "false");
      await expect(on).toHaveAccessibleDescription(
        "A notification tells you that a session needs attention, succeeded or failed while you were not looking at it.",
      );
      // The second can be changed only while the first is on.
      await expect(hide).toHaveAttribute("aria-checked", "false");
      await expect(hide).toHaveAttribute("aria-disabled", "true");
      // It keeps the keyboard, and a press changes nothing.
      await hide.focus();
      await page.keyboard.press("Enter");
      await hide.click({ force: true });
      await expect(hide).toHaveAttribute("aria-checked", "false");
      await expect(preview).toHaveText("The session's name Needs attention");
      await expect(says).toBeHidden();
      await expect(pane.getByRole("switch")).toHaveCount(2);
    });
  });
}

test("WUI-09: a browser that refuses its permission says so after the switches, and nothing is asked of the web monitor @all", async ({ page, web }) => {
  await standIn(page, "denied");
  await fed(page, web, live(false));
  await settings(page, "Notifications");
  const { pane, on, says } = tab(page);
  await expect(says).toBeHidden();
  await on.click();
  await expect(says).toHaveText(REFUSED);
  // The switches are still there, before the message, and off.
  await expect(pane.getByRole("switch")).toHaveCount(2);
  await expect(on).toHaveAttribute("aria-checked", "false");
  await expect(on).toHaveAttribute("aria-disabled", "false");
  const [switches, message] = [await pane.locator("#notification-switches").boundingBox(), await says.boundingBox()];
  expect((switches?.y ?? 0) + (switches?.height ?? 0)).toBeLessThanOrEqual(message?.y ?? 0);
  expect(await asked(page, "notifications_key")).toEqual([]);
  expect(await registered(page)).toEqual([]);
  expect(await page.evaluate(() => pushed)).toEqual([]);
});

test("WUI-09: a browser that has no notifications at this address says so in place of the switches @all", async ({ page, web }) => {
  // As an iPhone that is not on the Home Screen: it has workers, and they have no push manager.
  await page.addInitScript(() => {
    delete (globalThis as Record<string, unknown>).PushManager;
    delete (globalThis as Record<string, unknown>).pushManager;
  });
  await fed(page, web, live(false));
  await settings(page, "Notifications");
  const { pane } = tab(page);
  await expect(pane).toHaveText(UNABLE, { useInnerText: true });
  await expect(pane.getByRole("switch")).toHaveCount(0);
});

for (const layout of [{ name: "wide", width: 1280, height: 720 }, { name: "phone", ...PHONE }]) {
  test(`WUI-09: the switches, the preview and the message fit their tab: ${layout.name}`, async ({ page, web }) => {
    await standIn(page, "denied");
    await page.setViewportSize({ width: 1280, height: 720 });
    await fed(page, web, live(true, true));
    await settings(page, "Notifications");
    await page.setViewportSize(layout);
    const { pane, on, hide, preview, says } = tab(page);
    await expect(on).toHaveAttribute("aria-checked", "true");
    await expect(hide).toHaveAttribute("aria-checked", "true");
    await expect(hide).toHaveAttribute("aria-disabled", "false");
    // A browser that hides names is shown the fixed words.
    await expect(preview).toHaveText("climon2 A session needs attention");
    await page.screenshot({ path: test.info().outputPath(`on-${layout.name}.png`) });
    // The permission was taken away in the browser while they were on: the message follows.
    await page.evaluate(() => Notification.requestPermission());
    await page.getByRole("tab", { name: "Notifications", exact: true }).click();
    await expect(says).toHaveText(REFUSED);
    await page.screenshot({ path: test.info().outputPath(`refused-${layout.name}.png`) });
    // Nothing of the tab is wider than it, and each switch is one for a thumb.
    const width = await pane.evaluate((pane) => [pane.scrollWidth, pane.clientWidth]);
    expect(width[0]).toBeLessThanOrEqual(width[1]);
    for (const part of [on, hide]) {
      expect((await part.boundingBox())?.height).toBeGreaterThanOrEqual(44);
    }
    await tell(page, [browsers(false)]);
    await expect(on).toHaveAttribute("aria-checked", "false");
    await expect(preview).toHaveText("The session's name Needs attention");
    await page.screenshot({ path: test.info().outputPath(`off-${layout.name}.png`) });
  });
}

test("WREQ-13: the policy refuses text as markup, as a script and as a script's address, and its one exception registers the worker @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await standIn(page, "granted");
  await keepViolations(page);
  const response = await page.goto(web.address);
  expect(response?.headers()["content-security-policy"]).toBe(POLICY);
  await pair(page, web, clocks, used);

  // The page's script, as any script of the page, turns no text into
  // markup, into a script or into a script's address.
  const refused = await page.evaluate(async () => {
    const tries: Record<string, () => unknown> = {
      markup: () => (document.createElement("div").innerHTML = "<b>text</b>"),
      script: () => (document.createElement("script").text = "globalThis.ran = true"),
      address: () => (document.createElement("script").src = "/notify/worker.js"),
      worker: () => navigator.serviceWorker.register("/notify/worker.js", { scope: "/notify/" }),
    };
    const refused: Record<string, boolean> = {};
    for (const [name, tried] of Object.entries(tries)) {
      try {
        await tried();
        refused[name] = false;
      } catch (error) {
        refused[name] = error instanceof TypeError;
      }
    }
    return refused;
  });
  expect(refused).toEqual({ markup: true, script: true, address: true, worker: true });
  expect(await registered(page)).toEqual([]);

  // Notifications are turned on: the worker is registered, through the one
  // exception, and runs before the browser is asked to subscribe. It
  // controls no page.
  await settings(page, "Notifications");
  const { on, says } = tab(page);
  await on.click();
  const own = `${origin(web)}/notify/ ${origin(web)}/notify/worker.js activated`;
  await expect.poll(() => page.evaluate(() => pushed)).toEqual([
    { did: "subscribe", options: { userVisibleOnly: true, applicationServerKey: expect.stringMatching(/^[\w-]{87}$/) }, registered: [own], controlled: false },
    // The web monitor sends to no host that it does not know, and the stand-in's is none.
    { did: "unsubscribe" },
  ]);
  // So the web monitor took no subscription, and the worker is gone again.
  await expect(page.locator("#said")).toHaveText(HOST);
  await expect(on).toHaveAttribute("aria-checked", "false");
  await expect(says).toBeHidden();
  await expect.poll(() => registered(page)).toEqual([]);

  // The exception gives the worker's fixed address whatever it is given,
  // and there is no second one: neither under another name nor under its own.
  const second = await page.evaluate(() => {
    const types = (globalThis as unknown as { trustedTypes: { createPolicy(name: string, rules: object): unknown } }).trustedTypes;
    return ["another", "default", "climon2-worker"].map((name) => {
      try {
        types.createPolicy(name, { createHTML: (text: string) => text, createScriptURL: (text: string) => text });
        return `${name} was made`;
      } catch (error) {
        return `${name}: ${error instanceof TypeError}`;
      }
    });
  });
  expect(second).toEqual(["another: true", "default: true", "climon2-worker: true"]);
  // What the browser refused the test is all that it refused.
  const broken = await violations(page);
  expect([...new Set(broken)].sort()).toEqual(["require-trusted-types-for", "trusted-types"]);
  expect((await web.paired()).length).toBe(1);
});

/**
 * The notification worker of `context`, which from now on records what it
 * asks its browser for in the place of the browser's answer: each
 * notification it asks to be shown, with everything it gave, and each
 * address it asks to be opened.
 */
async function records(context: BrowserContext, web: WebMonitor): Promise<Worker> {
  const [worker] = context.serviceWorkers();
  expect(worker.url()).toBe(`${origin(web)}/notify/worker.js`);
  await worker.evaluate(() => {
    const scope = self as unknown as { registration: object; clients: object };
    globalThis.did = [];
    Object.defineProperty(scope.registration, "showNotification", {
      value: (...shown: unknown[]) => Promise.resolve(void did.push({ shown })),
    });
    Object.defineProperty(scope.clients, "openWindow", {
      value: (...opened: unknown[]) => Promise.resolve(void did.push({ opened })),
    });
  });
  return worker;
}

/** What `worker` asked its browser for since it `records`, in order. */
const asks = (worker: Worker) => worker.evaluate(() => did);

/**
 * Plays to `worker` a tap on a notification that it showed with `data`,
 * as the event that a browser gives it, and waits for what the worker
 * does of it. Gives how often the worker closed the notification.
 */
function taps(worker: Worker, data: unknown): Promise<number> {
  return worker.evaluate(async (data) => {
    let closed = 0;
    const waited: Promise<unknown>[] = [];
    const tap = Object.assign(new Event("notificationclick"), {
      notification: { data, close: () => void (closed += 1) },
      waitUntil: (done: Promise<unknown>) => void waited.push(done),
    });
    self.dispatchEvent(tap);
    await Promise.all(waited);
    return closed;
  }, data);
}

/** Has the browser's developer tools deliver `messages` to the notification worker of `page`, one after the other. */
async function delivers(context: BrowserContext, page: Page, web: WebMonitor, messages: string[]): Promise<void> {
  const tools = await context.newCDPSession(page);
  const found = new Promise<string>((resolve) => {
    tools.on("ServiceWorker.workerRegistrationUpdated", ({ registrations }) => {
      const own = registrations.find(({ scopeURL }) => scopeURL === `${origin(web)}/notify/`);
      if (own) {
        resolve(own.registrationId);
      }
    });
  });
  await tools.send("ServiceWorker.enable");
  const registrationId = await found;
  for (const data of messages) {
    await tools.send("ServiceWorker.deliverPushMessage", { origin: origin(web), registrationId, data });
  }
  await tools.detach();
}

/** A payload as the web monitor sends it, for the session that the number `tag` stands for. */
function payload(web: WebMonitor, title: string, body: string, tag: string): string {
  const notification = { title, body, navigate: `${origin(web)}/#notification=${tag}`, tag };
  return JSON.stringify({ web_push: 8030, notification });
}

test("WPUSH-10: the worker is there only while notifications are on, controls no page, shows what it was given and keeps nothing", async ({
  page,
  context,
  web,
}) => {
  await context.grantPermissions(["notifications"]);
  await standIn(page);
  await fed(page, web, live(false));
  await settings(page, "Notifications");
  const { on, hide } = tab(page);
  await expect(on).toHaveAttribute("aria-checked", "false");
  expect(await registered(page)).toEqual([]);
  // What the browser keeps for this address before there is a worker: the page's key, and no cache.
  const keeps = () => Promise.all([caches.keys(), indexedDB.databases().then((all) => all.map(({ name }) => name))]);
  const before = await page.evaluate(keeps);
  expect(before).toEqual([[], ["climon2"]]);

  await turnsOn(page);
  // The browser subscribed through the worker, once it ran, and the page
  // handed on where the subscription is sent and its two keys, and nothing else.
  const own = `${origin(web)}/notify/ ${origin(web)}/notify/worker.js`;
  expect(await page.evaluate(() => pushed)).toEqual([
    { did: "subscribe", options: { userVisibleOnly: true, applicationServerKey: KEY }, registered: [`${own} activated`], controlled: false },
  ]);
  expect(await asked(page, "notifications_on")).toEqual([
    { type: "notifications_on", id: expect.any(Number), endpoint: SUBSCRIPTION.endpoint, key: SUBSCRIPTION.keys.p256dh, secret: SUBSCRIPTION.keys.auth, renewal: false },
  ]);
  expect(await registered(page)).toEqual([own]);
  expect(await page.evaluate(() => navigator.serviceWorker.controller)).toBeNull();
  await expect(hide).toHaveAttribute("aria-disabled", "false");

  // Two messages for one session, one for another, and one that is no
  // payload of the web monitor's.
  const worker = await records(context, web);
  const markup = "<img src=x onerror=alert(1)> \u202e&amp;";
  await delivers(context, page, web, [
    payload(web, "alpha", "Needs attention", "41"),
    payload(web, "beta", "Failed", "77"),
    payload(web, markup, "Succeeded", "41"),
    JSON.stringify({ web_push: 8030, notification: { title: "x", body: "y", navigate: "https://elsewhere.example/", tag: "9", icon: "https://elsewhere.example/i.png" } }),
  ]);
  // Each is shown as it was given, as text, with the session's number as
  // the tag that asks to replace that session's older one, and nothing
  // that the web monitor did not send: no picture, no sound, no button.
  const says = (title: string, body: string, tag: string) => ({
    shown: [title, { body, tag, data: `${origin(web)}/#notification=${tag}` }],
  });
  await expect.poll(() => asks(worker)).toEqual([
    says("alpha", "Needs attention", "41"),
    says("beta", "Failed", "77"),
    says(markup, "Succeeded", "41"),
    // What is no payload of the web monitor's is shown as fixed words, and nothing of it.
    { shown: ["climon2", { body: "", tag: "", data: "" }] },
  ]);

  // The worker keeps nothing, and it answers no request.
  // It added no cache and no database to what the browser kept before.
  expect(await worker.evaluate(keeps)).toEqual(before);
  expect(await page.evaluate(() => navigator.serviceWorker.controller)).toBeNull();

  // The page's own defence still holds with its worker registered: a page
  // that is loaded again starts, under no worker, and its worker is still there.
  await page.reload();
  await page.getByRole("heading", { name: "Pair this browser" }).waitFor();
  expect(await page.evaluate(() => navigator.serviceWorker.controller)).toBeNull();
  expect(await registered(page)).toEqual([own]);

  // Turned off: the web monitor is asked, and then the worker and the subscription go.
  await fed(page, web, live(true));
  await settings(page, "Notifications");
  await expect(on).toHaveAttribute("aria-checked", "true");
  await on.click();
  const off = await request(page, "notifications_off");
  expect(await registered(page)).toEqual([own]);
  await tell(page, [{ type: "result", id: off, error: null }, browsers(false)]);
  await expect(on).toHaveAttribute("aria-checked", "false");
  await expect.poll(() => registered(page)).toEqual([]);
  await expect(hide).toHaveAttribute("aria-disabled", "true");
});

test("WPUSH-10: a browser whose notifications another browser or the serving machine turned off keeps no worker", async ({ page, context, web }) => {
  await context.grantPermissions(["notifications"]);
  await standIn(page);
  await fed(page, web, live(false));
  await settings(page, "Notifications");
  await turnsOn(page);
  const own = `${origin(web)}/notify/ ${origin(web)}/notify/worker.js`;
  expect(await registered(page)).toEqual([own]);
  await tell(page, [browsers(false)]);
  await expect(tab(page).on).toHaveAttribute("aria-checked", "false");
  await expect.poll(() => registered(page)).toEqual([]);
  expect((await page.evaluate(() => pushed)).map(({ did }) => did)).toEqual(["subscribe", "unsubscribe"]);

  // A page that is opened later, when they are off, removes what an earlier one left.
  await fed(page, web, live(false));
  await settings(page, "Notifications");
  await turnsOn(page);
  expect(await registered(page)).toEqual([own]);
  await fed(page, web, live(false));
  await expect.poll(() => registered(page)).toEqual([]);
});

test("WCMD-04: a card says how its browser's notifications stand, and turns them off and never on @all", async ({ page, web }) => {
  const [own] = (browsers(true) as { browsers: object[] }).browsers;
  const other = (id: string, name: string, on: boolean, working: boolean) => ({
    ...own,
    id,
    name,
    views: 0,
    since: null,
    notifications: on,
    notifications_working: working,
  });
  const listed = (tablet: boolean) => ({
    type: "browsers",
    browsers: [own, other("77aa01bc", "Kitchen tablet", tablet, tablet), other("0c77e1d4", "Laptop", true, false), other("11bb22cc", "Desk", false, false)],
    passkeys: [],
  });
  await fed(page, web, [...live(true).slice(0, -1), listed(true)]);
  await settings(page, "Paired browsers");
  const off = "Turn notifications off";
  for (const [name, stands, offered] of [
    ["Phone", "On", true],
    ["Kitchen tablet", "On", true],
    ["Laptop", "Not working", true],
    ["Desk", "Off", false],
  ] as const) {
    const card = cards(page, name);
    await card.locator("button.card").click();
    expect((await facts(card)).Notifications, name).toBe(stands);
    await expect(card.getByRole("button", { name: off }), name).toHaveCount(offered ? 1 : 0);
  }
  // Nothing in the list turns them on.
  await expect(page.locator("#browsers button").filter({ hasText: /notifications on/i })).toHaveCount(0);

  // With the keyboard alone: the request names the browser and nothing else.
  const tablet = cards(page, "Kitchen tablet");
  await tablet.getByRole("button", { name: off }).focus();
  await page.keyboard.press("Enter");
  const id = await request(page, "browser_mute");
  expect((await asked(page, "browser_mute"))[0]).toEqual({ type: "browser_mute", id, browser: "77aa01bc" });
  await tell(page, [{ type: "result", id, error: null }, listed(false)]);
  expect((await facts(tablet)).Notifications).toBe("Off");
  await expect(tablet.getByRole("button", { name: off })).toHaveCount(0);
  // The keyboard stays on the card whose button went.
  await expect(tablet.locator("button.card")).toBeFocused();
  await expect(page.locator("#said")).toHaveText("Notifications are off in Kitchen tablet.");
  // The others are as they were.
  expect((await facts(cards(page, "Laptop"))).Notifications).toBe("Not working");
  expect(await asked(page, "browser_mute")).toHaveLength(1);
});

for (const declared of [false, true]) {
  test(`WPUSH-06: a browser whose subscription is gone subscribes again when it next opens, with no press: ${declared ? "without" : "with"} a worker @all`, async ({
    page,
    web,
  }) => {
    await standIn(page, "granted", declared);
    // The user allowed notifications the last time that the browser was open.
    await page.addInitScript(() => void Notification.requestPermission());
    await fed(page, web, [...live(false).slice(0, -1), browsers(false, false, true)]);
    const key = await request(page, "notifications_key");
    await tell(page, [{ type: "result", id: key, error: null, key: KEY }]);
    const taken = await request(page, "notifications_on");
    // It says that nobody pressed anything, so that the web monitor sends no test notification.
    expect(await asked(page, "notifications_on")).toEqual([expect.objectContaining({ renewal: true })]);
    await tell(page, [{ type: "result", id: taken, error: null }, browsers(true)]);
    expect((await page.evaluate(() => pushed)).map(({ did }) => did)).toEqual(["subscribe"]);
    expect(await registered(page)).toEqual(declared ? [] : [`${origin(web)}/notify/ ${origin(web)}/notify/worker.js`]);
    await expect(page.locator("#said")).toBeHidden();
    await settings(page, "Notifications");
    await expect(tab(page).on).toHaveAttribute("aria-checked", "true");
  });
}

test("WPUSH-06: a browser whose subscription is gone is not asked for a permission that it does not give @all", async ({ page, web }) => {
  await standIn(page, "granted");
  await fed(page, web, [...live(false).slice(0, -1), browsers(false, false, true)]);
  await settings(page, "Notifications");
  await expect(tab(page).on).toHaveAttribute("aria-disabled", "false");
  await expect(tab(page).on).toHaveAttribute("aria-checked", "false");
  expect(await page.evaluate(() => Notification.permission)).toBe("default");
  expect(await asked(page, "notifications_key")).toEqual([]);
  expect(await registered(page)).toEqual([]);
});

for (const layout of [{ name: "wide", width: 1280, height: 720 }, { name: "phone", ...PHONE }]) {
  test(`WPUSH-05: a tap on the notification that says more occurred opens the sessions list of an open page: ${layout.name} @all`, async ({ page, web }) => {
    await page.setViewportSize(layout);
    await fed(page, web, live(false));
    const search = page.getByRole("combobox", { name: "Search sessions" });
    await page.evaluate(() => {
      location.hash = "#notification=77";
    });
    await expect.poll(() => asked(page, "notification_tap")).toHaveLength(1);
    await expect(search).toBeHidden();
    await page.evaluate(() => {
      location.hash = "#notification=0";
    });
    await expect(search).toBeVisible();
    expect(new URL(page.url()).hash).toBe("");
  });
}

test("WPUSH-10: a browser that shows a declared notification by itself gets no worker @all", async ({ page, web }) => {
  await standIn(page, "granted", true);
  await fed(page, web, live(false));
  await settings(page, "Notifications");
  await turnsOn(page);
  // The page subscribed with the browser's push manager for pages, and registered nothing.
  expect(await page.evaluate(() => pushed)).toEqual([
    { did: "subscribe", options: { userVisibleOnly: true, applicationServerKey: KEY }, registered: [], controlled: false },
  ]);
  expect(await asked(page, "notifications_on")).toEqual([
    { type: "notifications_on", id: expect.any(Number), endpoint: SUBSCRIPTION.endpoint, key: SUBSCRIPTION.keys.p256dh, secret: SUBSCRIPTION.keys.auth, renewal: false },
  ]);
  expect(await registered(page)).toEqual([]);
  // Turned off: the subscription is ended, and there is still no worker.
  const { on } = tab(page);
  await on.click();
  const off = await request(page, "notifications_off");
  await tell(page, [{ type: "result", id: off, error: null }, browsers(false)]);
  await expect(on).toHaveAttribute("aria-checked", "false");
  await expect.poll(async () => (await page.evaluate(() => pushed)).map(({ did }) => did)).toEqual(["subscribe", "unsubscribe"]);
  expect(await registered(page)).toEqual([]);
});

test("WPUSH-09: a tap on a notification hands an open page the number, and the page hands it to the web monitor", async ({ page, context, web }) => {
  await context.grantPermissions(["notifications"]);
  await standIn(page);
  await fed(page, web, live(false));
  await settings(page, "Notifications");
  await turnsOn(page);
  await page.evaluate(() => {
    globalThis.heard = [];
    navigator.serviceWorker.addEventListener("message", ({ data }) => heard.push(data));
  });
  // The tap, as the browser gives it to the worker, with what the worker showed.
  const worker = await records(context, web);
  const own = `${origin(web)}/#notification=4821093377190`;
  const elsewhere = "https://elsewhere.example/#notification=5";
  expect(await taps(worker, own)).toBe(1);
  await expect.poll(() => asked(page, "notification_tap")).toEqual([{ type: "notification_tap", notification: 4821093377190 }]);
  expect(await page.evaluate(() => heard)).toEqual([{ notification: 4821093377190 }]);
  // The page still shows what it showed: where it goes is the web monitor's to say.
  // One that names another address hands the page no number.
  expect(await taps(worker, elsewhere)).toBe(1);
  await expect.poll(() => page.evaluate(() => heard)).toEqual([{ notification: 4821093377190 }, { notification: null }]);
  expect(await asked(page, "notification_tap")).toHaveLength(1);
  expect(await asked(page, "session_select")).toEqual([]);

  // A browser that shows a declared notification itself puts the number in the page's address.
  await page.evaluate(() => {
    location.hash = "#notification=77";
  });
  await expect.poll(() => asked(page, "notification_tap")).toHaveLength(2);
  expect((await asked(page, "notification_tap"))[1]).toEqual({ type: "notification_tap", notification: 77 });
  expect(new URL(page.url()).hash).toBe("");
  // What is no such number is not handed on, whoever put it there.
  await page.evaluate(() => {
    location.hash = "#notification=abc";
    navigator.serviceWorker.dispatchEvent(new MessageEvent("message", { data: { notification: 9 } }));
    window.postMessage({ notification: 9 }, location.origin);
  });
  // A page without a connection hands on nothing: the tap is thrown away, as all that its user does then.
  await page.evaluate(() => ends());
  expect(await taps(worker, own)).toBe(1);
  await page.evaluate(() => {
    location.hash = "#notification=78";
  });
  await expect.poll(() => new URL(page.url()).hash).toBe("");
  expect(await asked(page, "notification_tap")).toHaveLength(2);

  // With no page open, a tap opens the page at its own address and at no
  // other, whatever the notification named: with the number, or without one.
  expect(await asks(worker)).toEqual([]);
  await page.goto("about:blank");
  for (const data of [own, elsewhere, "https://elsewhere.example/", `${origin(web)}/other#notification=5`, 5, null]) {
    expect(await taps(worker, data)).toBe(1);
  }
  const home = `${origin(web)}/`;
  expect(await asks(worker)).toEqual([{ opened: [own] }, { opened: [home] }, { opened: [home] }, { opened: [home] }, { opened: [home] }, { opened: [home] }]);
});

/** Pairs the browser of `page` from the pairing page that it shows, and waits until it has signed in. */
async function pairsHere(page: Page, web: WebMonitor, clocks: Clocks, used: Used): Promise<void> {
  const terminal = web.terminal(["web", "pair"]);
  await enterCode(page, await shownCode(terminal, used));
  await approve(terminal, await checkNumber(page), "keys");
  await clocks.advance(ASK_EVERY);
  await signedIn(page);
}

/** Every `hello` that `page` sends from now on. */
function hellos(page: Page): Record<string, unknown>[] {
  const said: Record<string, unknown>[] = [];
  page.on("websocket", (socket) => {
    socket.on("framesent", ({ payload }) => {
      const message = typeof payload === "string" ? JSON.parse(payload) : {};
      if (message.type === "hello") {
        said.push({ opened: message.opened, notification: message.notification, session: message.session });
      }
    });
  });
  return said;
}

test("WPUSH-09: a made-up notification opens the web view and gains nothing @all", async ({ page, web, clocks, used }) => {
  const program = await Program.start(web, "Fixture", used);
  await program.writes("ready");
  await pair(page, web, clocks, used);
  await choose(page, "Fixture");
  await shows(page, clocks, "ready");
  const said = hellos(page);

  // Opened as its user does: the browser comes back to the session it showed last.
  await page.goto(web.address);
  await signedIn(page);
  await shows(page, clocks, "ready");
  expect(said).toEqual([{ opened: "user", notification: null, session: null }]);

  // Opened by the tap on a notification that nobody sent: the number
  // leaves the address, the web view opens, and no session is shown: not
  // the one of a notification, which there was none of, and not the one
  // that the browser showed last.
  await page.goto("about:blank");
  await page.goto(`${web.address}#notification=4821093377190`);
  await signedIn(page);
  expect(new URL(page.url()).hash).toBe("");
  expect(said[1]).toEqual({ opened: "notification", notification: 4821093377190, session: null });
  await expect(page.locator("#sessions button")).toHaveCount(1);
  await expect(page.locator('#sessions [aria-current="true"]')).toHaveCount(0);
  await expect(page.locator("#view")).toContainText("No session selected.");
  // A step back, or a reload, brings no number back.
  await page.reload();
  await signedIn(page);
  expect(said[2]).toEqual({ opened: "user", notification: null, session: null });
  expect(said).toHaveLength(3);
});

test("WPUSH-09: a tap in a browser that is paired no longer gives the pairing page, and the number is used by nobody @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);
  const [{ name }] = await web.paired();
  const revoke = web.terminal(["web", "revoke", name as string]);
  await revoke.shows(`Revoked "${name}" (browser ID `);
  expect(await revoke.exit()).toBe(0);
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  const said = hellos(page);

  // A browser that puts the number in the address of a page that is open:
  // the pairing page takes it out and says it to nobody.
  await page.goto(`${web.address}#notification=4821093377190`);
  await expect.poll(() => new URL(page.url()).hash).toBe("");
  // A tap that opens the page.
  await page.goto("about:blank");
  await page.goto(`${web.address}#notification=4821093377190`);
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  await expect(page.locator("#pairing-said")).toHaveText(
    "This browser is no longer paired with this web monitor. It was revoked, or went unused too long.",
  );
  expect(new URL(page.url()).hash).toBe("");
  await expect(page.locator("#terminal")).toBeHidden();
  await expect(page.locator("#sessions > *")).toHaveCount(0);
  // The page answers its challenge and says why it opened in one go. So
  // the number went at most once, where the browser was quick enough, to
  // the web monitor that draws such numbers, which refused the sign-in and
  // acted on nothing after it.
  const tapped = { opened: "notification", notification: 4821093377190, session: null };
  const refused = said.length;
  expect(said).toEqual([tapped].slice(0, refused));

  // The browser is paired again from that page: the number is said no more.
  await pairsHere(page, web, clocks, used);
  expect(said.slice(refused)).toEqual([{ opened: "user", notification: null, session: null }]);
  await expect(page.locator('#sessions [aria-current="true"]')).toHaveCount(0);
});

test("WPUSH-09: a browser that has to pair first says the number of a tap to nobody @all", async ({ page, web, clocks, used }) => {
  const said = hellos(page);
  await page.goto(`${web.address}#notification=4821093377190`);
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  expect(new URL(page.url()).hash).toBe("");
  await pairsHere(page, web, clocks, used);
  expect(said).toEqual([{ opened: "user", notification: null, session: null }]);
});
