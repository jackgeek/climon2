// Draws the tab Notifications of Settings (WUI-09; resolution #1139, item
// 7): a switch with a line that says what is notified, then `Hide session
// names in notifications`, which can be changed only while the first is
// on, then what a notification says. One message takes their place where
// the serving machine offers no notifications and where this browser has
// none, and follows them where the browser refuses its permission. What
// they show, and how notifications are turned on and off, is
// notifications.ts's, and what the browser is asked for is registering.ts's.
//
// It also hears of a tap on a notification while the page is open (WPUSH-09):
// from the web monitor's own worker, or as a number that the browser put
// in the page's address. The number is handed to the web monitor and is
// kept nowhere. What is no such number is ignored (notified.ts).
//
// A switch that cannot be changed now keeps the keyboard and says that it
// is off limits: nothing is asked while a change is under way, and nothing
// while the connection is lost.
import type { Browser, Result, Setup } from "./messages";
import { Notifications } from "./notifications";
import { taken, tapped } from "./notified";
import { Registering } from "./registering";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the panel asks of the rest of the page. */
export type Asks = {
  /** Sends the request `type` with `fields`, and gives its number. */
  make(type: string, fields: object): number;
  /** Tells the user `text`. */
  say(text: string): void;
  /** The user tapped the notification that carried `number`. */
  tapped(number: number): void;
};

/** What of the browser a subscription uses, as this browser has it. */
function browser(): ConstructorParameters<typeof Registering>[0] {
  const has = globalThis as { pushManager?: never; trustedTypes?: never };
  return {
    address: location.origin,
    notifies: "Notification" in globalThis,
    pushes: "PushManager" in globalThis,
    push: has.pushManager,
    workers: navigator.serviceWorker as never,
    types: has.trustedTypes,
  };
}

/**
 * Ends this browser's subscriptions and unregisters the notification
 * worker, as "Forget this browser" does (resolution #1014, item 24).
 */
export function withdraw(): Promise<void> {
  return new Registering(browser()).withdraw();
}

/** Says `text` in `part`. A screen reader is told when it changes, and not when it is said again. */
function says(part: HTMLElement, text: string): void {
  if (part.textContent !== text) {
    part.textContent = text;
  }
}

/** Draws the switch `part` as `on` or off, which its user can change now or not. */
function switched(part: HTMLElement, on: boolean, free: boolean): void {
  part.setAttribute("aria-checked", String(on));
  part.setAttribute("aria-disabled", String(!free));
}

export class NotificationsPanel {
  private readonly heard = new AbortController();
  private readonly switches: Notifications;

  constructor(asks: Asks) {
    const { signal } = this.heard;
    const registering = new Registering(browser());
    this.switches = new Notifications({
      able: registering.able,
      permission: () => Notification.permission,
      ask: () => Notification.requestPermission(),
      subscribe: (key) => registering.subscribe(key),
      withdraw: () => registering.withdraw(),
      make: asks.make,
      say: asks.say,
      changed: () => this.draw(),
    });
    const pressed = (part: HTMLElement) => part.getAttribute("aria-checked") !== "true";
    const on = element("notifications-on");
    const hide = element("notifications-hide");
    on.addEventListener("click", () => this.switches.turns(pressed(on)), { signal });
    hide.addEventListener("click", () => this.switches.hides(pressed(hide)), { signal });
    // The browser's permission may have changed since the tab was last drawn.
    element("tab-notifications").addEventListener("click", () => this.draw(), { signal });
    const taps = (number: number | null) => {
      if (number !== null) {
        asks.tapped(number);
      }
    };
    navigator.serviceWorker?.addEventListener("message", (event) => taps(tapped(event, location.origin)), { signal });
    window.addEventListener(
      "hashchange",
      () =>
        taps(
          taken({
            hash: location.hash,
            path: location.pathname + location.search,
            replace: (path) => history.replaceState(history.state, "", path),
          }),
        ),
      { signal },
    );
    this.draw();
  }

  /** The web monitor said in `setup` whether it offers notifications. */
  offers(setup: Setup): void {
    this.switches.offers(setup);
  }

  /** The web monitor told the paired `browsers`, of which this one is the one that `setup` names. */
  lists(browsers: readonly Browser[], setup: Setup): void {
    this.switches.lists(browsers, setup);
  }

  /** The connection is `lost`, or there again. */
  loses(lost: boolean): void {
    this.switches.loses(lost);
  }

  /** The web monitor answered a request, which may be one of the panel's. */
  answered(result: Result): void {
    this.switches.answered(result);
  }

  /** Discards what it shows and what was under way, and hears nothing more. */
  close(): void {
    this.heard.abort();
    this.switches.close();
  }

  private draw(): void {
    const drawn = this.switches.drawn;
    element("notification-switches").hidden = !drawn.switches;
    switched(element("notifications-on"), drawn.on, drawn.free);
    switched(element("notifications-hide"), drawn.hide, drawn.hides);
    says(element("notification-title"), drawn.preview.title);
    says(element("notification-body"), drawn.preview.body);
    says(element("notifications-says"), drawn.says);
  }
}
