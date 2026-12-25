// The notification worker (resolution #927, item 34; resolution #1014,
// items 23 to 25; ADR 0020): the one script of the web monitor's that a
// browser runs while no page is open, in a browser that shows no
// notification by itself. It is served at one fixed address, and its scope
// holds no page, so it controls none.
//
// It does two things. It shows the message that a push service delivered,
// as that message declares itself. And when its user taps what it showed,
// it brings the page to the front, or opens it, and hands it the number
// that the notification carried. What it shows and where a tap goes is
// decided in notified.ts.
//
// It keeps nothing: it answers no request of a page, fills no cache, opens
// no storage and holds no key. A notification stays with the device until
// its user dismisses it, and the worker never reads one back.
//
// This file joins those decisions to the browser, and is built into a file
// of its own (build.ts). Nothing of the page's script is in it.
import { goes, shown } from "./notified";

/** A page of the web monitor's address, as the browser gives it to a worker. */
type Client = {
  focused: boolean;
  focus(): Promise<unknown>;
  postMessage(message: unknown): void;
};

/** What the browser is to the worker: its `self`. */
type Scope = {
  location: { origin: string };
  registration: {
    showNotification(title: string, options: { body: string; tag: string; data: string }): Promise<void>;
  };
  clients: {
    matchAll(options: { type: "window"; includeUncontrolled: true }): Promise<readonly Client[]>;
    openWindow(address: string): Promise<unknown>;
  };
  skipWaiting(): Promise<void>;
  addEventListener(type: "install", heard: () => void): void;
  addEventListener(type: "push", heard: (event: Pushed) => void): void;
  addEventListener(type: "notificationclick", heard: (event: Tapped) => void): void;
};

/** An event that the worker stays alive for until `done` is over. */
type Waited = { waitUntil(done: Promise<unknown>): void };
type Pushed = Waited & { data: { text(): string } | null };
type Tapped = Waited & { notification: { data: unknown; close(): void } };

const scope = self as unknown as Scope;

/**
 * The user tapped a notification that held `navigate`. A page that is open
 * is handed the number and comes to the front, where the browser lets it.
 * With none open, the page is opened at its own address.
 */
async function tapped(navigate: unknown): Promise<void> {
  const { address, number } = goes(navigate, scope.location.origin);
  const pages = await scope.clients.matchAll({ type: "window", includeUncontrolled: true });
  const page = pages.find(({ focused }) => focused) ?? pages.at(0);
  if (!page) {
    await scope.clients.openWindow(address);
    return;
  }
  page.postMessage({ notification: number });
  // The page has the number either way.
  await page.focus().catch(() => undefined);
}

// A new build's worker takes the place of the old one at once.
scope.addEventListener("install", () => void scope.skipWaiting());
scope.addEventListener("push", (event) => {
  const { title, body, tag, navigate } = shown(event.data?.text());
  event.waitUntil(scope.registration.showNotification(title, { body, tag, data: navigate }));
});
scope.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(tapped(event.notification.data));
});
