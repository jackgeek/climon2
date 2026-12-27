// The toast of the web view (resolutions #1137, #1139 and #1141; WTOAST-01
// and WTOAST-02; web view protocol, `toast`). The web monitor has the one
// queue and its rules, and tells each web view which toast to show now. The
// page holds that one and no other, and decides one thing: whether it has a
// clear spot for it. It answers when it shows the toast in full, when it has
// no spot for it, and when its user dismissed it.
//
// While the connection is there the web monitor says when a toast is over.
// Once it is lost nothing new is shown, and the toast that shows goes by the
// page's own clock. The next connection shows nothing of the one before.
//
// Where the toast goes and what it looks like is toast-box.ts's.
import { edge, ink } from "./colours";
import type { Kind, Row, Toast } from "./messages";

/** What the page answers of a toast, by the message that says it. */
export type Answer = "toast_shown" | "toast_blocked" | "toast_dismissed";

/** What a toast that is not shown waits for: a clear spot, or the end of what holds every toast back. */
type Why = "spot" | "held";

/** What puts a toast on the page. */
export type Draws = {
  /** Shows `toast` in a clear spot. Whether there is one: without, nothing of it is on the page. */
  shows(toast: Toast): boolean;
  /** Shows none. */
  hides(): void;
  /** Has a screen reader say `toast`. */
  says(toast: Toast): void;
  /** Leaves a screen reader nothing of a toast to find. */
  quiet(): void;
};

/** What the toasts ask of the rest of the page. */
export type Asks = {
  /** Whether the page can be seen. */
  visible(): boolean;
  /** Whether every toast but an announcement waits, as while Snapshot mode is on. */
  holds(): boolean;
  /** Whether what the user just did is thrown away, for the connection is lost. The user is told so. */
  thrown(): boolean;
  /** Answers the web monitor for the toast `id`. One that is blocked is `held` or not. */
  answers(how: Answer, id: number, held?: boolean): void;
  /** The page has room for a toast again: the web monitor is to hear its report once more. */
  again(): void;
  /** A toast came to lie over the session, or went. */
  changed(): void;
  /** The user goes to `session`. */
  goes(session: string): void;
  /** The user goes to the links dialog, to the relay called `name`, if the toast names one. */
  links(name: string | null): void;
};

/** Whether a toast of `kind` interrupts what a screen reader is saying. */
export function urgent(kind: Kind): boolean {
  return ["attention", "announcement"].includes(kind);
}

/**
 * The colour of `toast` where it has one of its own: a link toast has that
 * of the label which its relay's rows show now. Empty for every other toast,
 * which has the colour of its kind.
 */
export function tint({ kind, state }: Toast): string {
  return kind === "link" ? ink(state) : "";
}

/** What happened to the session of a toast whose own words are only what the session is called. */
const HAPPENED: Partial<Record<Kind, string>> = { attention: "Needs attention", failed: "Failed", succeeded: "Succeeded" };

/** The second line of `toast`, if it has one: what the web monitor says there, or else what happened, which the colour of the toast tells too. */
export function detailed({ kind, detail }: Pick<Toast, "kind" | "detail">): string {
  return detail ?? HAPPENED[kind] ?? "";
}

/** What stands between a session's name and its title in a toast. */
export const DOT = " • ";

/**
 * The words of `toast`, whose session is that of `row` if the page has it:
 * the session's name, in the session's colour, and the rest. Without a name
 * that the toast begins with, all of it is the rest.
 */
export function texts({ text }: Toast, row: Row | undefined): { name: string; colour: string; rest: string } {
  const name = row?.name;
  if (name && text.startsWith(name + DOT)) {
    return { name, colour: edge(row.colour), rest: text.slice(name.length + DOT.length) };
  }
  return { name: "", colour: "", rest: text };
}

export class Toasts {
  /** The toast that the web monitor has this web view show now. */
  private toast: Toast | undefined;
  /** Whether it is on the page, in full. */
  private seen = false;
  /** What the web monitor was told that it waits for, if it waits. */
  private blocked: Why | undefined;
  /** One that was taken away while there was no clear spot for it: with room again, the web monitor is told. */
  private withdrawn: Toast | undefined;
  /** The number of the toast that a screen reader was told last. One that lost its spot and has one again is not said twice. */
  private said: number | undefined;
  /** When the toast is over by the page's clock. Not there until it was shown. */
  private ends: number | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private lost = false;

  constructor(
    private readonly draws: Draws,
    private readonly asks: Asks,
  ) {}

  /** Whether a toast lies over the session now. */
  get shown(): boolean {
    return this.seen;
  }

  /** The web monitor has the web view show `toast` now, or none. */
  tells(toast: Toast | null): void {
    if (toast) {
      this.withdrawn = undefined;
    } else if (this.blocked) {
      this.withdrawn = this.toast;
    }
    this.toast = toast ?? undefined;
    this.blocked = this.ends = undefined;
    this.goes();
    this.places();
  }

  /** What is on the page, or what of it can be seen, may have changed: the toast is where it is clear, or waits. */
  places(): void {
    if (this.lost) {
      this.stays();
    } else if (this.toast) {
      this.offers(this.toast);
    } else if (this.withdrawn && this.fits(this.withdrawn)) {
      this.withdrawn = undefined;
      this.asks.again();
    }
  }

  /** The user tapped the toast: it is dismissed, and they go to its session, if it is about one, or to the relay in the links dialog, if it is about a link. */
  tapped(): void {
    const toast = this.over();
    if (toast) {
      this.follows(toast);
    }
  }

  /** The user goes to what `toast` is about. */
  private follows(toast: Toast): void {
    if (toast.session) {
      this.asks.goes(toast.session);
    } else if (toast.kind === "link") {
      this.asks.links(toast.machine);
    }
  }

  /** The user dismissed the toast. */
  dismissed(): void {
    this.over();
  }

  /** The connection is lost. A toast that shows stays for what is left of its time, and one that waits is dropped. */
  loses(): void {
    this.lost = true;
    clearTimeout(this.timer);
    if (this.seen) {
      this.timer = setTimeout(() => this.drops(), (this.ends as number) - Date.now());
    } else {
      this.drops();
    }
  }

  /** Discards what it shows and holds, and tells nobody. What the web monitor tells next is another connection's. */
  clear(): void {
    clearTimeout(this.timer);
    this.toast = this.withdrawn = this.said = this.ends = this.blocked = undefined;
    this.lost = false;
    this.leaves();
  }

  /** Whether there is a clear spot for `toast`, which is not shown. */
  private fits(toast: Toast): boolean {
    const fits = this.shows(toast);
    this.draws.hides();
    return fits;
  }

  /**
   * Whether the bell for the toast `id` rings on this page: it is on the
   * page, or toasts are held back, for which it rings as they come to wait.
   * Null is one that waits and has no number yet.
   */
  rings(id: number | null): boolean {
    return this.asks.holds() || (this.toast?.id === id && this.seen);
  }

  /** Whether `toast` is held back whatever room there is. */
  private held({ kind }: Toast): boolean {
    return kind !== "announcement" && this.asks.holds();
  }

  /** Shows `toast` if it need not wait, and there is a clear spot for it. Whether it does. */
  private shows(toast: Toast): boolean {
    return !this.held(toast) && this.draws.shows(toast);
  }

  /** Keeps the toast that shows in a clear spot once the connection is lost, or has it go for good. */
  private stays(): void {
    if (this.seen && !this.shows(this.toast as Toast)) {
      this.drops();
    }
  }

  /** The toast is over on a page whose connection is lost, which is told of no other. */
  private drops(): void {
    this.toast = undefined;
    this.goes();
  }

  /** Shows `toast` if there is a clear spot for it, and tells the web monitor when that is news. */
  private offers(toast: Toast): void {
    if (!this.asks.visible()) {
      return;
    }
    if (!this.shows(toast)) {
      this.waits(toast);
    } else if (!this.seen) {
      this.appears(toast);
    }
  }

  /** `toast` has come to be on the page. */
  private appears(toast: Toast): void {
    this.seen = true;
    this.blocked = undefined;
    this.ends ??= Date.now() + toast.remaining_ms;
    if (this.said !== toast.id) {
      this.draws.says(toast);
    }
    this.said = toast.id;
    this.asks.answers("toast_shown", toast.id);
    this.asks.changed();
  }

  /** `toast` cannot be shown now. */
  private waits(toast: Toast): void {
    const held = this.held(toast);
    const why = held ? "held" : "spot";
    if (this.blocked === why) {
      return;
    }
    this.blocked = why;
    this.asks.answers("toast_blocked", toast.id, held);
    this.goes();
  }

  /** The user is done with the toast. Which one it was, if there was one and there is a connection. */
  private over(): Toast | undefined {
    const { toast } = this;
    if (!toast || this.asks.thrown()) {
      return undefined;
    }
    this.asks.answers("toast_dismissed", toast.id);
    this.tells(null);
    return toast;
  }

  /** The toast that shows is on the page no more. */
  private goes(): void {
    if (this.leaves()) {
      this.asks.changed();
    }
  }

  /** Takes the toast that shows off the page. Whether one showed. */
  private leaves(): boolean {
    const { seen } = this;
    if (seen) {
      this.seen = false;
      this.draws.hides();
      this.draws.quiet();
    }
    return seen;
  }
}
