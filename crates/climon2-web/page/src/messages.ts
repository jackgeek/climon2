// The messages of the web view protocol that the page knows so far
// (docs/for-humans/protocol/web-view/README.md). The web monitor that sends
// them is of the page's own build, so their fields are as written here.

/** One session as the monitor lists it. Every text is plain text. */
export type Row = {
  /** Its session ID, with its relay's public key and `/` before it if it is a relay's. */
  session: string;
  name: string | null;
  title: string | null;
  command: string;
  status: string;
  /** When its status changed, in milliseconds since the Unix epoch. */
  changed: number;
  /** Its place among the monitor's groups, the first the smallest. */
  order: number;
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

/** What the web monitor sends after `hello`. */
export type Message =
  | { type: "setup" }
  | Monitor
  | Sessions
  | { type: "selection" }
  | Preferences
  // What the page does with these three comes with the Settings panel (#1360).
  | { type: "browsers" }
  | { type: "pairing" }
  | { type: "notice" }
  | { type: "ping" }
  | { type: "pong" };

/**
 * The page's first message once it has signed in, from a page that the user
 * opened and that shows no session yet.
 */
export function hello(visible: boolean, focused: boolean): string {
  return JSON.stringify({
    type: "hello",
    opened: "user",
    session: null,
    notification: null,
    report: {
      visible,
      focused,
      presence: "covered",
      size: null,
      scrolled: false,
      highlighted: null,
    },
  });
}
