// The notification switches of this browser in Settings (WUI-09, WPUSH-10;
// resolution #927, items 21 to 25; resolution #1139, item 7): what they
// show, and how notifications are turned on and off.
//
// Whether a browser's notifications are on is the web monitor's to say: it
// tells every web view with the paired browsers, and the switches show
// what it told of this browser and nothing else. The page keeps no
// subscription and no key. Both are the browser's.
//
// Notifications are turned on in four steps, each of which can end it.
// The user is asked for the browser's permission, in the press that asked
// for notifications. The web monitor is asked for the key to subscribe
// with (`notifications_key`). The browser subscribes at its push service,
// through the notification worker where it needs one. The subscription is
// handed to the web monitor (`notifications_on`), which keeps it or
// refuses it. Whenever that ends without notifications being on, the
// browser is asked to end its subscription and to unregister the worker:
// a worker is there only while notifications are on.
//
// A push service can end a subscription. The web monitor then says so of
// this browser, which makes another as soon as it has a connection, in the
// same steps but the first (WPUSH-06; resolution #927, item 32). Nobody
// pressed anything for it. So it happens only while the browser's permission
// stands, the user is never asked for it, and is told nothing when it fails:
// their notifications are then off, as the switch shows. It is tried once on
// each connection.
//
// A step waits for the answer on its own connection. A lost connection
// ends what was under way, and a subscription that was made meanwhile is
// ended.
import type { Browser, Keyed, Result, Setup } from "./messages";

/** What the browser says of its permission to show notifications. */
export type Permission = "default" | "granted" | "denied";

/** A browser's subscription at its push service, as `notifications_on` names its fields. */
export type Subscription = { endpoint: string; key: string; secret: string };

/** What the switches ask of the browser and of the rest of the page. */
export type Around = {
  /** Whether this browser can show notifications at this address. */
  able: boolean;
  /** The browser's permission as it stands. */
  permission(): Permission;
  /** Asks the user for the permission, and gives how it stands then. */
  ask(): Promise<Permission>;
  /** Subscribes at the browser's push service with `key`, in place of any subscription it had. */
  subscribe(key: string): Promise<Subscription>;
  /** Ends the browser's subscription and unregisters the notification worker. */
  withdraw(): Promise<void>;
  /** Sends the request `type` with `fields`, and gives its number. */
  make(type: string, fields: object): number;
  /** Tells the user `text`. */
  say(text: string): void;
  /** What the switches show has changed. */
  changed(): void;
};

/** What the panel draws. */
export type Drawn = {
  /** The one message that is there: in place of the switches, or after them. Empty for none. */
  says: string;
  /** Whether the switches are there. */
  switches: boolean;
  /** Whether notifications are on, and whether they hide session names. */
  on: boolean;
  hide: boolean;
  /** Whether the first switch can be changed now, and whether the second can. */
  free: boolean;
  hides: boolean;
  /** What a notification says, as this browser would show one. */
  preview: { title: string; body: string };
};

/** The serving machine's setting is off, or its files are damaged. */
export const OFF = "Notifications are off on the serving machine.";
/** The browser has no notifications at this address. */
export const UNABLE =
  "This browser cannot show notifications here. On an iPhone or iPad, add climon2 to the Home Screen and open it from there.";
/** The user, or the browser for them, refused the permission. */
export const REFUSED =
  "This browser does not allow notifications from this address. Allow them in the browser's settings, then turn them on here.";
/** The browser made no subscription. */
const UNSUBSCRIBED = "This browser could not subscribe to notifications.";
/** The web monitor does not send to the browser's push service. Which host that is, the serving machine says. */
const HOST = "Notifications cannot be turned on in this browser. Run c2 web status on the serving machine to see why.";
/** What the page says of a refusal that came with no words. */
const FAILED = "The web monitor could not do that.";

/** What the page says of `error`, with which a request was refused. */
function refusal(error: NonNullable<Result["error"]>): string {
  return error.code === "push_host" ? HOST : (error.text ?? FAILED);
}

/**
 * How far a change is. It waits for the answer to the request `id`, or it
 * has no request: then it waits for the user's answer to the browser, or
 * for the browser's push service. The request asked for what `waits`
 * names, or to `hide` session names or to show them. A `quiet` one is not
 * its user's: they are told nothing of it.
 */
type Step = { waits?: "key" | "on" | "off"; id?: number; hide?: boolean; quiet?: boolean };

/** How a browser's notifications stand at the web monitor, and whether they are off because its push service `ended` its subscription. */
type Mine = { on: boolean; hide: boolean; ended?: boolean };

/** Whether the web monitor said that the notifications of `mine` are off. */
const off = (mine: Mine | undefined) => mine?.on === false;

/** What a notification says: with the session's name, and with the fixed words of a browser that hides it. */
const NAMED = { title: "The session's name", body: "Needs attention" };
const HIDDEN = { title: "climon2", body: "A session needs attention" };

export class Notifications {
  /** Whether the web monitor offers notifications. Unknown until it said. */
  private offered: boolean | undefined;
  /** How this browser's stand, once the web monitor told. */
  private mine: Mine | undefined;
  /** The change that is under way, if one is. */
  private step: Step | undefined;
  /** Whether there is no connection to ask on: so it is until the page is told otherwise. */
  private lost = true;
  /** Whether the browser tried on this connection to make another subscription for one that ended. */
  private tried = false;

  constructor(private readonly around: Around) {}

  /** The web monitor said in `setup` whether it offers notifications. */
  offers(setup: Pick<Setup, "notifications"> | undefined): void {
    this.offered = setup?.notifications;
    this.around.changed();
  }

  /**
   * The web monitor told the paired `browsers`, of which this one has the
   * browser ID `browser` at `address`.
   */
  lists(browsers: readonly Browser[], { browser, address }: Pick<Setup, "browser" | "address">): void {
    const own = browsers.find((one) => one.id === browser && one.address === address);
    this.tells(own && { on: own.notifications, hide: own.hide_names, ended: own.notifications_ended });
  }

  /**
   * This browser's notifications stand as `mine` says. When the web
   * monitor says that they are off, and they were not known to be, the
   * browser keeps no subscription and no worker, unless it is to make
   * another subscription.
   */
  private tells(mine: Mine | undefined): void {
    const went = off(mine) && !off(this.mine) && !this.step;
    this.mine = mine;
    if (went && !this.renewable) {
      void this.around.withdraw();
    }
    this.renews();
    this.around.changed();
  }

  /** Whether the browser is to make another subscription for one that ended, now or once it has a connection. */
  private get renewable(): boolean {
    const allowed = this.said().switches && this.around.permission() === "granted";
    return this.mine?.ended === true && allowed && !this.tried;
  }

  /** Has the browser make another subscription for one that ended, when it can now. */
  private renews(): void {
    if (this.renewable && this.free) {
      this.tried = true;
      this.step = { waits: "key", id: this.around.make("notifications_key", {}), quiet: true };
    }
  }

  /** The connection is `lost`, or there again. What was under way on it is over. */
  loses(lost: boolean): void {
    this.lost = lost;
    this.step = undefined;
    this.tried = false;
    this.renews();
    this.around.changed();
  }

  /** Nothing is known any more: the web view is closed. */
  close(): void {
    this.offered = undefined;
    this.mine = undefined;
    this.loses(true);
  }

  /** Whether a switch can be changed now. */
  private get free(): boolean {
    return !this.lost && !this.step && this.mine !== undefined;
  }

  /** What the panel draws now. */
  get drawn(): Drawn {
    // A browser that the web monitor has not told of has them off.
    const { on = false, hide }: Partial<Mine> = this.mine ?? {};
    const { free } = this;
    const hidden = on && hide === true;
    return { ...this.said(), on, hide: hidden, free, hides: free && on, preview: hidden ? HIDDEN : NAMED };
  }

  /** The message that is there, and whether the switches are. */
  private said(): Pick<Drawn, "says" | "switches"> {
    if (this.offered === undefined) {
      return { says: "", switches: false };
    }
    if (!this.offered) {
      return { says: OFF, switches: false };
    }
    if (!this.around.able) {
      return { says: UNABLE, switches: false };
    }
    return { says: this.around.permission() === "denied" ? REFUSED : "", switches: true };
  }

  /** The user turns this browser's notifications `on`, or off. */
  turns(on: boolean): void {
    const { free, switches, on: was } = this.drawn;
    if (!free || !switches || on === was) {
      return;
    }
    if (on) {
      this.asks();
    } else {
      this.step = { waits: "off", id: this.around.make("notifications_off", {}) };
    }
    this.around.changed();
  }

  /** The user chooses whether this browser's notifications `hide` session names. */
  hides(hide: boolean): void {
    if (this.drawn.hides && this.drawn.switches) {
      this.step = { id: this.around.make("notifications_hide_names", { hide }), hide };
      this.around.changed();
    }
  }

  /**
   * Asks the user for the browser's permission, at once, and then the web
   * monitor for its key. A browser that fails to ask has not allowed it.
   */
  private asks(): void {
    const mine: Step = {};
    this.step = mine;
    const asked = new Promise<Permission>((resolve) => {
      resolve(this.around.ask());
    });
    void asked.then(
      (permission) => this.allowed(mine, permission === "granted"),
      () => this.allowed(mine, false),
    );
  }

  /** The browser `granted` its permission to the change at `mine`, or did not. */
  private allowed(mine: Step, granted: boolean): void {
    if (this.step !== mine) {
      return;
    }
    this.step = granted ? { waits: "key", id: this.around.make("notifications_key", {}) } : undefined;
    this.around.changed();
  }

  /** The web monitor answered a request with `result`, which may be one of these. */
  answered(result: Result): void {
    const { step } = this;
    if (step?.id === result.id) {
      this.moves(step, result);
    }
  }

  /** `result` answers the request that the change at `step` waits for. */
  private moves(step: Step, result: Result): void {
    if (result.error) {
      this.fails(step, step.waits === "on", refusal(result.error));
    } else if (step.waits === "key") {
      this.keyed(step, (result as Partial<Keyed>).key);
    } else {
      this.done(step);
    }
  }

  /** The web monitor gave `key` to subscribe with to the change at `step`. An answer without one is no key. */
  private keyed(step: Step, key: string | undefined): void {
    if (key === undefined) {
      this.fails(step, false, FAILED);
    } else {
      this.subscribes(step, key);
    }
  }

  /** The web monitor did what the change at `step` asked for: it turned them on or off, or chose what they hide. */
  private done(step: Step): void {
    const on = step.waits !== "off";
    this.mine = { on, hide: step.hide === true };
    this.step = undefined;
    if (!on) {
      void this.around.withdraw();
    }
    this.around.changed();
  }

  /**
   * The change is over and came to nothing: the user is told `text`, unless
   * it was a `quiet` one. What the browser `made` for it is taken back, and what
   * is left of a subscription that ended.
   */
  private fails({ quiet }: Step, made: boolean, text: string): void {
    this.step = undefined;
    if (made || quiet) {
      void this.around.withdraw();
    }
    if (!quiet) {
      this.around.say(text);
    }
    this.around.changed();
  }

  /** Has the browser subscribe with `key`, for a change that is `quiet` or not, and hands the subscription to the web monitor. */
  private subscribes({ quiet }: Step, key: string): void {
    const mine: Step = { quiet };
    this.step = mine;
    const { around } = this;
    const made = new Promise<Subscription>((resolve) => {
      resolve(around.subscribe(key));
    });
    void made.then(
      ({ endpoint, key, secret }) => {
        if (this.step === mine) {
          // A subscription that is made again with no press is a renewal: it gets no test notification.
          const renewal = quiet === true;
          this.step = { ...mine, waits: "on", id: around.make("notifications_on", { endpoint, key, secret, renewal }) };
        } else {
          // The connection that asked is gone: nobody is told of this subscription.
          void around.withdraw();
        }
      },
      () => {
        if (this.step === mine) {
          this.fails(mine, true, UNSUBSCRIBED);
        } else {
          // The browser may have begun what nobody waits for any more.
          void around.withdraw();
        }
      },
    );
  }
}
