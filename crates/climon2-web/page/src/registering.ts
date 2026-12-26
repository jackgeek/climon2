// How this browser comes to a subscription at its push service, and what
// is left of it once notifications are off (WPUSH-10, WREQ-13; resolution
// #927, items 5 and 34; resolution #1014, items 9 and 23 to 25; ADR 0021).
//
// - A browser that pushes to the page itself needs no worker, and gets
//   none. Any other subscribes through the notification worker, which is
//   registered then, at its one scope, which holds no page, and with its
//   one script (own.ts). So a worker is there only while notifications
//   are on, or are being turned on.
// - The page's policy lets no script turn text into a script's address,
//   with one named exception, `climon2-worker`, which gives the worker's
//   fixed address whatever it is given. The page makes it when it first
//   registers the worker, once, and makes no other.
// - A registration is used only when it is the web monitor's own
//   (foreign.ts), and only once its worker runs.
// - The page hands on where a subscription is sent and its two keys, and
//   keeps none of them.
// - Once notifications are off, the browser is asked to end every
//   subscription of this address that the page can reach and to
//   unregister the worker. What it refuses does not keep the rest.
import { type Registration, own, withdrawn } from "./foreign";
import type { Subscription } from "./notifications";
import { OWN_SCOPE, OWN_SCRIPT } from "./own";

/** The name of the policy's one exception. */
const EXCEPTION = "climon2-worker";

/** The browser's Trusted Types: `trustedTypes`. */
type Types = {
  createPolicy(
    name: string,
    rules: { createScriptURL(given: string): string },
  ): { createScriptURL(given: string): unknown };
};

/** A subscription, as the browser has it. */
type Subscribed = { toJSON(): unknown; unsubscribe(): Promise<boolean> };

/** A push manager, as the browser has it. */
type Push = {
  getSubscription(): Promise<Subscribed | null>;
  subscribe(options: { userVisibleOnly: true; applicationServerKey: string }): Promise<Subscribed>;
};

/** A worker that the page waits for. */
type Running = { scriptURL: string; state: string; addEventListener(type: "statechange", hears: () => void): void };

/** A registration that subscribes. */
type Pushing = Registration & { pushManager: Push } & Record<"installing" | "waiting" | "active", Running | null>;

/** The browser's workers: `navigator.serviceWorker`. */
type Workers = {
  controller: object | null;
  register(script: unknown, options: { scope: string; updateViaCache: "none" }): Promise<Pushing>;
  getRegistrations(): Promise<readonly Pushing[]>;
};

/** What of the browser a subscription uses. */
export type Browser = {
  /** The address the page was loaded from, as the browser states it. */
  address: string;
  /** Whether it has notifications. */
  notifies: boolean;
  /** Whether its workers have a push manager. */
  pushes: boolean;
  /** The push manager of the page itself, where the browser pushes to a page without a worker. */
  push: Push | undefined;
  /** Its workers, where it has any. */
  workers: Workers | undefined;
  /** Its Trusted Types, where it has them. */
  types: Types | undefined;
};

/** Ends the subscription of `push`, if it has one. */
const ended = (push: Push) => push.getSubscription().then((held) => held?.unsubscribe());

/** Ends the subscription of `push`, where the browser has such a push manager. */
const each = (push: Push | undefined) => push && ended(push);

/**
 * Waits until the worker of `registration` runs. It fails when there is
 * none, and when the browser threw the worker away.
 */
function active(registration: Pushing): Promise<void> {
  const { installing, waiting, active } = registration;
  const worker = (installing ?? waiting ?? active) as Running;
  // What fails in here fails the wait.
  return new Promise((resolve, reject) => {
    const looks = () => {
      if (worker.state === "activated") {
        resolve();
      } else if (worker.state === "redundant") {
        reject(new Error());
      }
    };
    worker.addEventListener("statechange", looks);
    looks();
  });
}

/** Where `subscribed` is sent and its two keys, as the browser says them. It fails when one is no text. */
function handed(subscribed: Subscribed): Subscription {
  const { endpoint, keys } = subscribed.toJSON() as { endpoint: unknown; keys: { p256dh: unknown; auth: unknown } };
  const told = [endpoint, keys.p256dh, keys.auth];
  if (!told.every((one) => typeof one === "string")) {
    // The browser made no subscription that can be handed on.
    throw new Error();
  }
  const [to, key, secret] = told as string[];
  return { endpoint: to, key, secret };
}

export class Registering {
  /** The worker's address as the browser takes it, once the page made it. */
  private script: unknown;

  constructor(private readonly browser: Browser) {}

  /** Whether this browser can show notifications at this address. */
  get able(): boolean {
    const { notifies, pushes, push, workers } = this.browser;
    return notifies && (push !== undefined || (pushes && workers !== undefined));
  }

  /** The worker's address, through the policy's one exception where the browser has such. */
  private address(): unknown {
    const { types } = this.browser;
    this.script ??= types
      ? types.createPolicy(EXCEPTION, { createScriptURL: () => OWN_SCRIPT }).createScriptURL(OWN_SCRIPT)
      : OWN_SCRIPT;
    return this.script;
  }

  /** Registers the worker, and gives its push manager once it runs. */
  private async registered(): Promise<Push> {
    const { workers, address } = this.browser;
    const registration = await (workers as Workers).register(this.address(), {
      scope: OWN_SCOPE,
      updateViaCache: "none",
    });
    if (!own(registration, address)) {
      // The browser registered what is not the web monitor's own worker.
      throw new Error();
    }
    await active(registration);
    return registration.pushManager;
  }

  /** Subscribes at the browser's push service with `key`, in place of any subscription it had. */
  async subscribe(key: string): Promise<Subscription> {
    const push = this.browser.push ?? (await this.registered());
    await ended(push);
    return handed(await push.subscribe({ userVisibleOnly: true, applicationServerKey: key }));
  }

  /** Ends the browser's subscriptions and unregisters the notification worker. */
  async withdraw(): Promise<void> {
    const { address, workers, push } = this.browser;
    // A browser with no workers, and one that does not list them, has none of this address.
    const found = await workers?.getRegistrations().catch(() => undefined);
    const ours = found?.filter((registration) => own(registration, address));
    // What the browser refuses does not keep the rest.
    await Promise.allSettled([
      each(push),
      ours && Promise.allSettled(ours.map((registration) => each(registration.pushManager))),
    ]);
    await withdrawn(address, workers);
  }
}
