// The state of the web view connection, as the page knows it (resolution
// #1015, items 1 to 5 and 8; web view protocol, Close codes): whether it is
// lost, what the page says of that, and when something last came on it. It
// reads no clock of its own and touches nothing of the browser: bar.ts
// draws what it holds.
//
// A connection that is lost stays lost here. From that moment nothing
// passes `sends`, and nothing is kept there either, so no later connection
// has anything of this one to send.
//
// What is still to come joins here. Connecting again (#1386) adds the way
// back from lost and the state of an attempt. What the page does for each
// close code (#1387) decides it from the code that `lose` is given. The ten
// minutes after which the page is emptied (#1389) count from `heard` of
// what is lost, on the clock that this is given.
import { moved } from "./retained";

/** What the bar says of a loss for which the web monitor gave no reason. */
const UNCERTAIN = "Connection lost. Reconnecting...";

/** What the bar says for each close code by which the web monitor gave a reason. */
const REASONS = new Map([
  [4001, "The web monitor is restarting"],
  [4002, "The web monitor was stopped"],
  [4004, "This address is no longer served"],
]);

/** What the bar says of a connection that ended with `code`, or with none. */
export function reason(code: number | undefined): string {
  return REASONS.get(code as number) ?? UNCERTAIN;
}

/** The time of day of `at`, as the bar writes it. */
export function clock(at: Date): string {
  return [at.getHours(), at.getMinutes(), at.getSeconds()]
    .map((part) => `${part}`.padStart(2, "0"))
    .join(":");
}

/** The keys that type nothing by themselves. */
const MODIFIERS = ["Shift", "Control", "Alt", "AltGraph", "Meta", "CapsLock", "NumLock", "ScrollLock", "Fn"];

/**
 * Whether `key`, pressed in a session that is only read, would have been
 * typed into it: no key that moves the user in what they read
 * (retained.ts), none with Ctrl, Alt or the command key, which stay the
 * browser's, and none that only changes what another key gives.
 */
export function typed(key: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">): boolean {
  const held = key.ctrlKey || key.metaKey || key.altKey;
  return !held && !MODIFIERS.includes(key.key) && moved(key, { page: 1, all: 1 }) === undefined;
}

/** A connection that is lost. */
export type Lost = {
  /** What the bar says of it. */
  says: string;
  /** When something last came on it, in ms of the page's clock. */
  heard: number;
};

export class Loss {
  /** When something last came, or the connection began. */
  private last: number;
  private over: Lost | undefined;

  /** `now` reads the page's clock, in ms. */
  constructor(private readonly now: () => number) {
    this.last = now();
  }

  /** Something came on the connection. */
  heard(): void {
    this.last = this.now();
  }

  /** The connection is over, closed with `code` if with any. Only the first time counts. Returns the loss. */
  lose(code: number | undefined): Lost {
    this.over ??= { says: reason(code), heard: this.last };
    return this.over;
  }

  /** The loss, once the connection is lost. */
  get lost(): Lost | undefined {
    return this.over;
  }

  /**
   * What sends with `send` while the connection is there. Once it is lost
   * a message goes nowhere and is not kept.
   */
  sends<Message>(send: (message: Message) => void): (message: Message) => void {
    return (message) => {
      if (!this.over) {
        send(message);
      }
    };
  }
}
