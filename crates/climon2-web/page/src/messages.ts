// The messages of the web view protocol that the page knows so far
// (docs/for-humans/protocol/web-view/README.md). The web monitor that sends
// them is of the page's own build, so their fields are as written here.

import type { Entry } from "./fit";

/** One session as the monitor lists it. Every text is plain text. */
export type Row = {
  /** Its session ID, with its relay's public key and `/` before it if it is a relay's. */
  session: string;
  /** The name of its relay if it is a relay's. */
  machine: string | null;
  name: string | null;
  title: string | null;
  command: string;
  /** The token of its colour, such as `bright-blue`. */
  colour: string | null;
  note: string | null;
  /** Its status as one word of a closed set, such as `needs_attention`. */
  state: string;
  /** The letter that stands for its status in a circle. */
  letter: string | null;
  status: string;
  /** When its status changed, in milliseconds since the Unix epoch. */
  changed: number;
  /** Its place among the monitor's groups, the first the smallest. */
  order: number;
  /** What Delete offers, or that one is under way. */
  delete: "terminate" | "remove" | "pending";
  /** What the button that confirms that offer says. Null while a Delete is under way. */
  delete_label: string | null;
  /** Why its latest Delete ended no session, if it did not. */
  delete_error: string | null;
};

/** What does not change while the page is connected, as far as the page uses it. */
export type Setup = {
  type: "setup";
  /** The browser ID of this browser, and the address it was paired at. */
  browser: string;
  address: string;
  /** The least width of the wide layout, in CSS pixels. */
  wide_from_px: number;
  /** The status items of the header and of the strip. Null where the user set none. */
  header_items: Entry[] | null;
  strip_items: Entry[] | null;
  /** Whether a browser can turn notifications on. */
  notifications: boolean;
};

/** The monitor as a whole. */
export type Monitor = {
  type: "monitor";
  starting: { total: number; ready: number } | null;
  discovery_error: string | null;
  /** How many connected sessions need attention. */
  attention: number;
};

/** Rows that are new or changed, and the sessions no longer listed. */
export type Sessions = { type: "sessions"; rows: Row[]; gone: string[]; complete: boolean };

/**
 * The web view preferences, one set that every web view shares
 * (docs/for-humans/behaviour/web-monitor/preferences.md).
 */
export type Preferences = {
  type: "preferences";
  key_mode: "direct" | "prefixed";
  sidebar: "expanded" | "collapsed" | "closed";
  /** In CSS pixels, as is the next. Each layout keeps them within its limits. */
  sidebar_width: number;
  annotations_height: number;
  drawers_hidden: boolean;
  font_size_wide: number;
  font_size_phone: number;
  /** The keys and buttons of the key row, in order, by their names. */
  key_row: string[];
  bell: boolean;
  first_run_hint_shown: boolean;
  strip_decorations: boolean;
  screen_reader_mode: boolean;
  minimum_contrast: boolean;
  phone_zoom: boolean;
};

/** What the web view shows. */
export type Selection = {
  type: "selection";
  /** The session reference of the session it selected, if any. */
  session: string | null;
  /** What it draws in the session's place: the session itself for `live` alone. */
  view: "none" | "live" | "history" | "placeholder" | "empty" | "too_large";
  control: string | null;
  message: string | null;
  older_omitted: boolean;
};

/** A session to draw from the start. Its bytes follow in binary messages. */
export type Show = {
  type: "show";
  /** The restoration number, above that of every earlier `show`. */
  restoration: number;
  session: string;
  columns: number;
  rows: number;
};

/** The one answer to a request. */
export type Result = {
  type: "result";
  id: number;
  error: { code: string; text: string | null } | null;
};

/** The part `number` of the request `id` came, and every one before it. */
export type PartAck = { type: "part_ack"; id: number; number: number };

/** What the web monitor sends after `hello`. */
export type Message =
  | Setup
  | Monitor
  | Sessions
  | Selection
  | Show
  | Result
  | PartAck
  | { type: "input_discarded" }
  | Preferences
  // What the page does with these three comes with the tabs of Settings that show them (#1360).
  | { type: "browsers" }
  | { type: "pairing" }
  | { type: "notice" }
  | { type: "ping" }
  | { type: "pong" };

/** A terminal's size, in cells. */
export type Size = { columns: number; rows: number };

/** How the web view presents its session. */
export type Report = {
  /** Whether the page can be seen. */
  visible: boolean;
  /** Whether it has the keyboard focus. */
  focused: boolean;
  presence: "covered" | "glanced" | "viewed";
  /** The size it can show a session at. Null when it has no room for one. */
  size: Size | null;
  /** Whether it is scrolled back from the newest output. */
  scrolled: boolean;
  highlighted: string | null;
};

/** The identifier of a page: 32 hexadecimal digits, made of 16 random `bytes`. */
export function pageId(bytes = crypto.getRandomValues(new Uint8Array(16))): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/**
 * The first message of the page `page` once it has signed in. A page that
 * the user opened and that has shown no web view yet says so. One that has
 * shown one connects again by itself, and names the session that it showed
 * last, if it showed any: `shown`.
 */
export function hello(report: Report, page: string, shown?: { session: string | null }): string {
  return JSON.stringify({
    type: "hello",
    opened: shown ? "itself" : "user",
    page,
    session: shown?.session ?? null,
    notification: null,
    report,
  });
}
