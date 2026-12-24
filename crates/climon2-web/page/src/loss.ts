// The state of the web view connection, as the page knows it (resolution
// #1015, items 1 to 5 and 8; web view protocol, Close codes): whether a
// connection is there, when something last came on it, and what the page
// says from a loss until another one is there. It reads no clock of its own
// and touches nothing of the browser: bar.ts draws what it holds.
//
// A connection is there once it has told the page its state, and until it is
// lost. A lost one stays lost, and the next has a `Loss` of its own. Only
// while it is there does anything pass `sends`, and nothing is kept there,
// so no connection has anything of the one before it to send, nor of what
// the user did between the two.
//
// What the page shows of a connection that is lost is kept for ten minutes
// and no longer (resolution #1015, items 6 and 19; WLOSS-05). They count from
// when something last came on the connection that was there, on the page's
// clock, so a page that slept counts the time it slept. `Outage` says when
// they are over, once: what is emptied then is web-view.ts's.
//
// What is still to come joins here. What the page does for each close code
// (#1387) adds its words to `REASONS`.

/** The close code of a web view that gave way to another, or found no place. The page does not try again by itself. */
export const DISPLACED = 4005;

/** The close code of a web view that there was no memory for. The page does not try again by itself. */
export const NO_ROOM = 4006;

/** What the bar says of a loss for which the web monitor gave no reason. */
const UNCERTAIN = "Connection lost. Reconnecting...";

/** What the bar says for each close code by which the web monitor gave a reason. */
const REASONS = new Map([
  [4001, "The web monitor is restarting"],
  [4002, "The web monitor was stopped"],
  [4004, "This address is no longer served"],
  [DISPLACED, "Closed because too many web views were open"],
  [NO_ROOM, "The web monitor has no room for another web view"],
]);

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
 * typed into it: none with Ctrl, Alt or the command key, which stay the
 * browser's, and none that only changes what another key gives. A key that
 * moves the user in what they read is the pane's (history-pane.ts), and
 * does not come here.
 */
export function typed(key: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">): boolean {
  const held = key.ctrlKey || key.metaKey || key.altKey;
  return !held && !MODIFIERS.includes(key.key);
}

/** What the bar says of a connection that is lost. */
export type Lost = {
  /** What is lost, and why. */
  says: string;
  /** When the page was last told something, in ms of its clock. Not there when it never was. */
  heard: number | undefined;
};

/** For how long the page keeps what it shows after it was last told something, in ms. */
export const KEPT = 600_000;

/** The time without a connection, from a loss until another connection is there. */
export class Outage {
  private lost: Lost | undefined;
  /** The next look at whether the page is to be emptied. */
  private timer: ReturnType<typeof setTimeout> | undefined;

  /**
   * `now` reads the page's clock, in ms. `empty` is called once the page
   * was told nothing for `KEPT`, with what the bar says from then on: the
   * page shows nothing but that.
   */
  constructor(
    private readonly now: () => number,
    private readonly empty: (lost: Lost) => void,
  ) {}

  /**
   * A connection that was there, heard of last at `heard`, or an attempt is
   * over, closed with `code` if with any. The last reason that the web
   * monitor gave stays, and so does the time of what the page shows. Returns
   * what the bar says now. A page that was told nothing for `KEPT` by then
   * is emptied first.
   */
  ends(code: number | undefined, heard?: number): Lost {
    const { lost } = this;
    const says = REASONS.get(code as number) ?? lost?.says ?? UNCERTAIN;
    this.lost = { says, heard: lost ? lost.heard : heard };
    this.looks();
    return this.lost;
  }

  /** A connection is there again. */
  over(): void {
    clearTimeout(this.timer);
    this.lost = undefined;
  }

  /**
   * Looks whether the page was told nothing for `KEPT`, and has it emptied
   * if so. It names no time from then on: what it was the time of is gone.
   * Otherwise it looks again when that is due. The page looks by itself
   * then, and whoever finds that it slept or is seen again looks before
   * doing anything else.
   */
  looks(): void {
    clearTimeout(this.timer);
    const { lost } = this;
    if (lost?.heard === undefined) {
      return;
    }
    const left = lost.heard + KEPT - this.now();
    if (left > 0) {
      this.timer = setTimeout(() => this.looks(), left);
      return;
    }
    this.lost = { says: lost.says, heard: undefined };
    this.empty(this.lost);
  }
}

/** One connection. */
export class Loss {
  /** When something last came, or the connection began. */
  private last: number;
  private open = false;

  /** `now` reads the page's clock, in ms. */
  constructor(private readonly now: () => number) {
    this.last = now();
  }

  /** Something came on the connection. */
  heard(): void {
    this.last = this.now();
  }

  /** For how long nothing came, in ms. */
  get quiet(): number {
    return this.now() - this.last;
  }

  /** The connection has told the page its state: it is there from now on. */
  arrives(): void {
    this.open = true;
  }

  /** The connection is over. Returns when something last came on it, if it was there. */
  lose(): number | undefined {
    const { there } = this;
    this.open = false;
    return there ? this.last : undefined;
  }

  /** Whether the connection is there. */
  get there(): boolean {
    return this.open;
  }

  /**
   * What sends with `send` while the connection is there. Before and after
   * that a message goes nowhere and is not kept.
   */
  sends<Message>(send: (message: Message) => void): (message: Message) => void {
    return (message) => {
      if (this.there) {
        send(message);
      }
    };
  }
}
