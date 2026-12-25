// The list of paired browsers in Settings (WREV-05, WREV-06; resolution
// #1132, items 4 and 15 to 20; web view protocol, `browsers`): what a card
// says of each browser, which one is this browser, how its notifications
// stand (resolution #927, item 23), and what the user is told of an answer
// to what they asked there. The list is the web
// monitor's, told whole at every change, and says who is connected now and
// nothing of the past, nor which session a browser shows.
//
// A browser's name is text that a browser supplied. The web monitor keeps
// it without control characters and at most 64 bytes long. The page cleans
// a name the same way before it sends one and again before it shows one,
// and only ever shows it as text.
import type { Browser, Result } from "./messages";

/** The most bytes of a name that are kept. */
export const NAME_MOST = 64;

/** The control characters: C0, DEL and C1. */
const CONTROLS = /[\u0000-\u001f\u007f-\u009f]/g;

const encoder = new TextEncoder();

/**
 * `text` as a browser's name is kept: without control characters, without
 * the spaces around it, and at most 64 bytes of UTF-8, cut between two
 * characters. Empty when nothing of it can name a browser.
 */
export function named(text: string): string {
  let kept = "";
  let bytes = 0;
  for (const character of text.replace(CONTROLS, "").trim()) {
    bytes += encoder.encode(character).length;
    if (bytes > NAME_MOST) {
      break;
    }
    kept += character;
  }
  return kept.trimEnd();
}

/** The local day and time of `seconds` since the Unix epoch, such as `2030-01-01 09:05`. */
export function when(seconds: number): string {
  const at = new Date(seconds * 1000);
  const two = (part: number) => `${part}`.padStart(2, "0");
  const day = [at.getFullYear(), two(at.getMonth() + 1), two(at.getDate())].join("-");
  return `${day} ${two(at.getHours())}:${two(at.getMinutes())}`;
}

/** What the list says of one paired browser at one address. */
export type Card = {
  /** What tells it from every other card: its browser ID and its address. */
  key: string;
  /** Its browser ID, which stays while its name may change or be shared. */
  id: string;
  name: string;
  /** Whether it is the browser of this page. */
  own: boolean;
  connected: boolean;
  /** How many web views it has and since when, or that it has none. */
  connection: string;
  /** When it was paired. */
  paired: string;
  /** When it was last used. A connected one is in use now. */
  used: string;
  /** How its notifications stand: on, off, or on and not sent. */
  notifications: string;
  /** Whether it has notifications that can be turned off. */
  notified: boolean;
  address: string;
};

/** How the notifications of a browser stand, in a word or two. */
function notifications(browser: Browser): string {
  if (!browser.notifications) {
    return "Off";
  }
  return browser.notifications_working ? "On" : "Not working";
}

/** How many web views a browser has, and since when the earliest is connected. */
function connection({ views, since }: Browser): string {
  if (views === 0) {
    return "Not connected";
  }
  const count = views === 1 ? "1 web view" : `${views} web views`;
  return since === null ? count : `${count}, since ${when(since)}`;
}

/** The cards of `browsers`, in their order. `own` is this page's browser ID and the address it was paired at. */
export function cards(
  browsers: readonly Browser[],
  own: { browser: string; address: string },
): Card[] {
  return browsers.map((browser) => {
    const { id, address, views } = browser;
    return {
      key: `${id} ${address}`,
      id,
      name: named(browser.name),
      own: id === own.browser && address === own.address,
      connected: views > 0,
      connection: connection(browser),
      paired: when(browser.paired),
      used: views > 0 ? "Now" : when(browser.last_used),
      notifications: notifications(browser),
      notified: browser.notifications,
      address,
    };
  });
}

/** One line for all of `cards`: how many browsers are paired, and how many are connected. */
export function summary(cards: readonly Pick<Card, "connected">[]): string {
  const connected = cards.filter((card) => card.connected).length;
  return `${cards.length} paired browser${cards.length === 1 ? "" : "s"}, ${connected} connected`;
}

/** What the page says of a refusal by its code. Any other is told in the web monitor's words. */
const REFUSED = new Map([
  ["gone", "That browser is no longer paired."],
  ["full", "32 browsers are paired already. Revoke one before you pair another."],
]);

/** What the page says of a refusal that came with no words. */
const FAILED = "The web monitor could not do that.";

/** The requests about paired browsers that wait for their answer, and what the user is told of each. */
export class Answers {
  private readonly waiting = new Map<number, string | undefined>();

  /** The request `request` was sent. `done` is what the user is told when it is done, if anything. */
  awaits(request: number, done?: string): void {
    this.waiting.set(request, done);
  }

  /** What the user is told of `result`, if it answers a request that waits here and has something to say. */
  answered({ id, error }: Result): string | undefined {
    if (!this.waiting.has(id)) {
      return undefined;
    }
    const done = this.waiting.get(id);
    this.waiting.delete(id);
    return error ? (REFUSED.get(error.code) ?? error.text ?? FAILED) : done;
  }
}
