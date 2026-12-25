// What the page says when its user did something that sends nothing else
// (web view protocol, `acted`; #2181), such as scrolling back, selecting text
// or opening a panel. By it and by all else that counts as a use the web
// monitor knows which web view was used longest ago, which gives way when
// there are too many.
//
// The page does not list what its user can do. It hears that they did
// something, and looks afterwards whether anything was sent that counts. So
// what is added to the page needs nothing here. What the page does by itself,
// such as drawing output, taking a new size or connecting again, comes with
// none of these events.
import type { Bytes } from "./bytes";
import { MODIFIERS } from "./loss";

/** How long after a use another one is not worth a message, in ms: the protocol allows one `acted` in this time. */
const OFTEN = 10_000;

const ACTED = JSON.stringify({ type: "acted" });

/** What the page sends by itself on a connection that is there. All else that it sends is something its user did. */
const OWN = ["ack", "part_ack", "policy_violation", "report", "toast_blocked", "toast_shown"];

/**
 * How the browser says that the user did something: with the mouse or a
 * finger once it is lifted, by which a text is selected and a list scrolled,
 * with the wheel, or with a key. A screen reader brings a click alone.
 */
const WAYS = ["click", "pointerup", "pointercancel", "wheel", "keyup"];

/** What the user of one connection does. */
export class Acts {
  /** When something was last sent that counts as a use. */
  private used = Number.NEGATIVE_INFINITY;

  /** `now` reads the page's clock, in ms. What `send` really sends is told to `sent`. */
  constructor(
    private readonly now: () => number,
    private readonly send: (message: string) => void,
  ) {}

  /** The page sent `message`. */
  sent(message: string | Bytes): void {
    // Terminal bytes are what the user typed, or did with the mouse.
    if (typeof message !== "string" || !OWN.includes(JSON.parse(message).type)) {
      this.used = this.now();
    }
  }

  /** The user did something. It is said, unless a use was sent within the last 10 seconds. */
  acted(): void {
    if (this.now() - this.used >= OFTEN) {
      this.send(ACTED);
    }
  }
}

/**
 * Tells the acts of the latest connection, which `latest` gives, of all that
 * the user does in `page`, until `signal`. Each is told once everything that
 * hears it is done, and to the connection that it was made on. Of acts that
 * come at once the last is told.
 */
export function hears(page: EventTarget, latest: () => Pick<Acts, "acted"> | undefined, signal: AbortSignal): void {
  let telling: ReturnType<typeof setTimeout> | undefined;
  const heard = (event: Event) => {
    const acts = latest();
    if (!MODIFIERS.includes((event as KeyboardEvent).key)) {
      clearTimeout(telling);
      telling = setTimeout(() => acts?.acted());
    }
  };
  for (const way of WAYS) {
    page.addEventListener(way, heard, { capture: true, signal });
  }
  // What waits holds the connection, and by it the session's text.
  signal.addEventListener("abort", () => clearTimeout(telling));
}
