// What the notification worker decides (resolution #927, items 26, 27 and
// 34; ADR 0020; threat model, THR-16): what it shows of a message that a
// push service delivered, and where a tap on it goes. The worker itself
// (worker.ts) only joins this to the browser.
//
// A notification proves nothing and grants nothing. What a tap carries to
// the page is one number, which the web monitor drew at random for a session
// and which means nothing to anybody else. The page hands it to the web
// monitor on a connection that it has signed in on as always.
//
// - The worker shows what the payload declares, and nothing else: its
//   title, its body and its tag, as text. The tag asks the device to
//   replace the older notification that has the same one.
// - A message that is not the web monitor's payload is still shown, for a
//   browser may take a subscription away from a worker that shows nothing.
//   It is shown as fixed words that name no session.
// - A tap opens the page at its own address, and never another address,
//   whatever the notification holds.
import { OWN_SCRIPT } from "./own";

/** The number of the notification that says that more occurred. It stands for no session: a tap opens the sessions list. */
export const MORE = 0;

/** The mark of the declarative format of Web Push. */
const FORMAT = 8030;

/** What a notification shows, and the address that it holds for a tap. */
export type Shown = { title: string; body: string; tag: string; navigate: string };

/** What is shown of a message that is no payload of the web monitor's. An empty tag replaces nothing. */
export const PLAIN: Shown = { title: "climon2", body: "", tag: "", navigate: "" };

/** The fields of what a payload declares, in order. */
const FIELDS: readonly (keyof Shown)[] = ["title", "body", "tag", "navigate"];

/**
 * What `held`, the `notification` of a payload, shows: only when it is
 * exactly the four texts. It fails for what holds no fields at all.
 */
function declared(held: Record<string, unknown>): Shown | undefined {
  const whole = Object.keys(held).length === FIELDS.length && FIELDS.every((name) => typeof held[name] === "string");
  return whole ? (held as Shown) : undefined;
}

/**
 * What the worker shows of `data`, the text of a message that a push
 * service delivered: what the web monitor's payload declares, or the fixed
 * words when it is none. Whatever cannot be read as the payload is none.
 */
export function shown(data: string | undefined): Shown {
  try {
    const payload = JSON.parse(data as string) as { web_push: unknown; notification: Record<string, unknown> };
    const marked = payload.web_push === FORMAT && Object.keys(payload).length === 2;
    return (marked ? declared(payload.notification) : undefined) ?? PLAIN;
  } catch {
    return PLAIN;
  }
}

/** The part of an address that holds a notification's number, from its `#` on: a whole number from 0, in decimal. */
const NUMBERED = /^#notification=(0|[1-9][0-9]*)$/;

/**
 * The number that `hash` holds, the part of an address from its `#` on:
 * one that a page holds exactly, and null for anything else.
 */
export function numbered(hash: string): number | null {
  const found = NUMBERED.exec(hash);
  const number = found ? Number(found[1]) : null;
  return Number.isSafeInteger(number) ? number : null;
}

/** What the browser's address is to the page (link.ts). */
type Address = { hash: string; path: string; replace(path: string): void };

/**
 * Takes the number of a notification out of `address`, when it holds one,
 * and gives it: a tap on that notification opened the page. The address
 * is left without it, in the same entry of the tab's history. Null when
 * the address holds none, and when it could not be taken out. An address
 * that holds no such number is left as it is.
 */
export function taken(address: Address): number | null {
  const number = numbered(address.hash);
  if (number === null) {
    return null;
  }
  try {
    address.replace(address.path);
  } catch {
    return null;
  }
  return number;
}

/** What `data` holds as its `notification`, when it holds that and nothing else. */
function carried(data: unknown): unknown {
  const held = Object.entries((data ?? {}) as object);
  return held.length === 1 && held[0][0] === "notification" ? held[0][1] : null;
}

/**
 * The number of the notification that the user tapped, as the worker of
 * the page at `origin` told a page that was open: `data` from the worker
 * `source`. Null for anything that is not exactly the number, and for
 * what any other script sent.
 */
export function tapped({ data, source }: { data: unknown; source: unknown }, origin: string): number | null {
  const own = (source as { scriptURL?: unknown } | null)?.scriptURL === `${origin}${OWN_SCRIPT}`;
  const number = own ? carried(data) : null;
  return Number.isSafeInteger(number) && (number as number) >= 0 ? (number as number) : null;
}

/** Where a tap goes: an address of the page's own, and the number that it carries, if any. */
export type Tap = { address: string; number: number | null };

/**
 * Where a tap on a notification goes that holds `navigate`, for the worker
 * of the page at `origin`: to the page's own address with the number, when
 * `navigate` is exactly that, and to the page's own address alone for
 * anything else.
 */
export function goes(navigate: unknown, origin: string): Tap {
  const root = `${origin}/`;
  const own = typeof navigate === "string" && navigate.startsWith(`${root}#`);
  const number = own ? numbered(navigate.slice(root.length)) : null;
  return number === null ? { address: root, number } : { address: `${root}#notification=${number}`, number };
}
