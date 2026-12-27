// The push service of a browser, as a test has it: the browser's own
// `subscribe` is never called, and what stands in gives a subscription whose
// address is at a host that is reserved. So no test leaves this machine.
import type { Page } from "@playwright/test";

declare global {
  /** What the stand-in for the browser's push service was asked, in order. */
  var pushed: { did: string; options?: unknown; registered?: string[]; controlled?: boolean }[];
}

/** The subscription that the stand-in makes. Its host is reserved for examples: nothing is ever sent there. */
export const SUBSCRIPTION = {
  endpoint: "https://push.example.net/push/stand-in",
  keys: { p256dh: "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs", auth: "cQ7cSmWxtJvqHvlOxpDdAg" },
};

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
export async function standIn(page: Page, permission?: "granted" | "denied", declared = false, endpoint = SUBSCRIPTION.endpoint): Promise<void> {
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
    { subscription: { ...SUBSCRIPTION, endpoint }, permission, declared },
  );
}
