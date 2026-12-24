// What the page reports of its content security policy (web view protocol,
// `policy_violation`; resolution #1014, item 10): the browser refused the
// page something, and the page says which rule and from which origin. No
// address takes such a report. It goes to the web monitor on the connection
// the page has signed in on, and a page that has not signed in sends
// nothing: what it has to report waits.
//
// A report holds a rule's name and an origin and nothing else of the
// violation: no path, no query, no sample of what was written. The web
// monitor checks both again, and records them or counts them.

/** The most violations that wait for a connection. Later ones are not kept. */
export const WAITING_MOST = 16;

/** The most violations that are reported on one connection. */
export const SENT_MOST = 64;

/** The most characters of a rule's name and of a word that are sent. */
const TEXT_MOST = 64;

/** What stands for a blocked address that is no address and no word. */
const OTHER = "other";

/** A word as a browser gives it for what it refused, such as `inline`. */
const WORD = /^[a-z-]+$/;

/** What the page uses of the browser's event for a violation. */
export type Violation = Pick<SecurityPolicyViolationEvent, "effectiveDirective" | "blockedURI">;

/**
 * Where what the browser refused would have come from, of `uri` as the
 * browser gives it: a word of the browser's as it is, of an address its
 * origin alone, and of an address that has none its scheme.
 */
export function blocked(uri: string): string {
  if (WORD.test(uri)) {
    return uri.slice(0, TEXT_MOST);
  }
  try {
    const { origin, protocol } = new URL(uri);
    return origin === "null" ? protocol.slice(0, -1) : origin;
  } catch {
    return OTHER;
  }
}

/** The violations of one page, and the connection they are reported on. */
export class Violations {
  private readonly waiting: string[] = [];
  private send: ((message: string) => void) | null = null;
  /** How many more may be reported on the connection. */
  private left = 0;

  /** The browser refused the page something: reported now, or once the page has signed in. */
  seen({ effectiveDirective, blockedURI }: Violation): void {
    const message = JSON.stringify({
      type: "policy_violation",
      directive: effectiveDirective.slice(0, TEXT_MOST),
      blocked: blocked(blockedURI),
    });
    if (this.send) {
      this.say(this.send, message);
    } else if (this.waiting.length < WAITING_MOST) {
      this.waiting.push(message);
    }
  }

  /**
   * The page signed in and said `hello` on a connection, which takes a
   * message with `send`: what waited is reported on it, and what comes.
   */
  connected(send: (message: string) => void): void {
    this.send = send;
    this.left = SENT_MOST;
    for (const message of this.waiting.splice(0)) {
      this.say(send, message);
    }
  }

  /** The connection is over. What comes waits for the next one. */
  lost(): void {
    this.send = null;
  }

  private say(send: (message: string) => void, message: string): void {
    if (this.left > 0) {
      this.left -= 1;
      send(message);
    }
  }
}
