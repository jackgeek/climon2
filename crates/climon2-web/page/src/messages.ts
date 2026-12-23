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

/** What the web monitor sends after `hello`. */
export type Message =
  | { type: "setup" }
  | Monitor
  | Sessions
  | { type: "selection" }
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
