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
  /** Why its annotations cannot be changed now, if they cannot. */
  annotate: string | null;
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
  /** Whether the header and the strip may name a key. */
  show_key_hints: boolean;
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

/** One relay that the monitor remembers. Its name is plain text. */
export type Relay = {
  /** Its public key in hexadecimal, with which the session reference of each of its sessions begins. */
  relay: string;
  /** The name that the web monitor remembers it by. */
  name: string;
  /** Whether its link is down, other than by its user's disconnect. */
  down: boolean;
  /** The status of its link as one word: `linked`, or one of the closed set of a row's `state`. */
  state: string;
  /** The same in the monitor library's words, as the links dialog shows it. */
  label: string;
  /** The version of its program, once a link told it. */
  version: string | null;
  /** The address that reaches it. */
  address: string;
  /** The day it was last linked, or the library's word for never. */
  last_linked: string;
  /** The fingerprint of its key, to compare with its own screen. */
  fingerprint: string;
  /** The day it was paired with. */
  paired: string;
  /** Why its link is down and what to do next, while it is. */
  reason: string | null;
  /** The relay commands that apply to it now, in the order of the dialog's buttons. */
  commands: RelayCommand[];
};

/** A relay command, as a row of relays names it. */
export type RelayCommand = "pair" | "pair_again" | "edit" | "disconnect" | "reconnect" | "forget";

/** Every relay that the monitor remembers, in the order of the links dialog, and whether changes to them are not followed. */
export type Relays = { type: "relays"; rows: Relay[]; notice: boolean };

/** A key of a command, by the name that the monitor library has for it, such as `Ctrl+5`. */
export type Bound = {
  key: string;
  /** What gave the command this key. */
  source: "default" | "settings" | "saved" | "fixed";
  /** Why it may not reach the page, as the web monitor says it. */
  warnings: string[];
};

/** The keys of every command of the monitor library. They are the same in every web view. */
export type Bindings = {
  type: "bindings";
  /** The key after which another runs a command, or is sent on. */
  prefix: string;
  /** The key that takes control on the take control screen. */
  take_control: string;
  commands: {
    id: string;
    name: string;
    /** The heading that the key bindings screen lists it under. */
    group: string;
    /** The session that it acts on: the highlighted row's where a list has the keyboard, and else the selected one, or always that. */
    session: "target" | "selected" | null;
    /** Where its keys act: everywhere, or inside this one element. */
    scope: "everywhere" | "placeholder" | "annotations_editor" | "links_dialog";
    /** Where its keys come from, or that it has none. */
    source: Bound["source"];
    /** Whether the saved key bindings file has an entry for it that cannot be used. */
    ignored: boolean;
    keys: Bound[];
  }[];
  /** What is wrong with the saved key bindings file, if something is. */
  notice: string | null;
};

/** The commands that cannot run now for the session that the web view selected, and why. */
export type Availability = { type: "availability"; commands: { id: string; reason: string }[] };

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

/**
 * The answer to a `passkey_begin` that was not refused: what the browser
 * needs to have a device make a passkey, each as base64url text.
 */
export type Begun = Result & {
  error: null;
  challenge: string;
  /** The value a device knows the user by. */
  user: string;
  /** The credential IDs of the passkeys there are already. */
  exclude: string[];
};

/** The answer to a `snapshot_take` that was done. */
export type Copied = Result & {
  error: null;
  /** Whether older history was left out of the snapshot. */
  older_omitted: boolean;
};

/** One row of a session's screen or history, as plain text. */
export type TextRow = {
  text: string;
  /** Whether its text goes on in the next row. */
  wrapped: boolean;
};

/** A part of the snapshot that the request `id` asked for. */
export type Part = { type: "part"; id: number; number: number; rows: TextRow[]; last: boolean };

/** A part of the clipboard copy that the request `id` asked for: the next piece of its text, as the session copied it. */
export type CopyPart = { type: "part"; id: number; number: number; text: string; last: boolean };

/**
 * The answer to a `notifications_key` that was not refused: the public
 * half of the home's notification key, as base64url text, with which a
 * browser subscribes.
 */
export type Keyed = Result & { error: null; key: string };

/** The answer to a `relay_pair` that paired: the relay, and what it is called. */
export type Linked = Result & {
  error: null;
  /** The relay's public key in hexadecimal. */
  relay: string;
  /** The name it is remembered by now. */
  name: string;
  /** The name the relay suggested for itself. */
  suggested: string;
  /** The fingerprint of its key, to compare with its own screen. */
  fingerprint: string;
  /** Whether it was remembered already, and so keeps its name. */
  known: boolean;
};

/** The part `number` of the request `id` came, and every one before it. */
export type PartAck = { type: "part_ack"; id: number; number: number };

/** One paired browser at one address. Its name is text that a browser supplied. */
export type Browser = {
  /** Its browser ID. */
  id: string;
  name: string;
  /** The address it was paired at. */
  address: string;
  /** When it was paired, in seconds since the Unix epoch, as is the next. */
  paired: number;
  last_used: number;
  /** How many web views it has now. */
  views: number;
  /** When the earliest of them connected, in seconds since the Unix epoch. Null when it has none. */
  since: number | null;
  /** Whether its notifications are on. */
  notifications: boolean;
  /**
   * Whether they are on and are sent: false while its push host is not
   * among those the serving machine sends to, and while they are off.
   */
  notifications_working: boolean;
  /**
   * Whether they were on and its push service ended the browser's
   * subscription: the browser is to make another. Then they are off.
   */
  notifications_ended: boolean;
  /** Whether they say fixed words in place of a session's name. Only while they are on. */
  hide_names: boolean;
};

/** One passkey. Its name is text that a browser supplied. */
export type Passkey = {
  /** Its passkey ID. */
  id: string;
  name: string;
  /** When it was added, in seconds since the Unix epoch. */
  added: number;
  /** The web monitor does not keep when a passkey was last used. */
  last_used: null;
};

/** Every paired browser, in the order they were paired, and every passkey, in the order they were added. */
export type Browsers = { type: "browsers"; browsers: Browser[]; passkeys: Passkey[] };

/** A pairing of another browser that this paired browser started: its code, or the browser that entered it. */
export type Invited =
  | { state: "code"; address: string; code: string; expires_ms: number }
  | { state: "check"; address: string; check_number: string; suggested_name: string };

/** The pairing that this paired browser started, as it stands now. Null when none is under way. */
export type Pairing = { type: "pairing"; pairing: Invited | null };

/** A brief message for this web view alone, as plain text. */
export type Notice = { type: "notice"; text: string };

/** What a toast is about. */
export type Kind =
  | "attention"
  | "failed"
  | "succeeded"
  | "copy"
  | "overflow"
  | "notice"
  | "hint"
  | "announcement"
  | "link"
  | "unconfirmed";

/** A toast, as every web view is told it. */
export type Toast = {
  id: number;
  kind: Kind;
  /** The session it is about, to which a tap goes. */
  session: string | null;
  /** The name of the session's relay, or of the relay that a `link` toast is about, as the web monitor remembers it. */
  machine: string | null;
  /** For a `link` toast, the status of the relay's link as one word of the closed set of a row's `state`. */
  state: string | null;
  text: string;
  detail: string | null;
  /** How much of its time is left. */
  remaining_ms: number;
};

/** The toast that the web view is to show now, or null for none. */
export type Toasted = { type: "toast"; toast: Toast | null };

/** The bell rings for the toast with this number, or with null for one that waits and has none yet. */
export type Rung = { type: "bell"; toast: number | null };

/** What the web monitor sends after `hello`. */
export type Message =
  | Setup
  | Monitor
  | Sessions
  | Relays
  | Selection
  | Bindings
  | Availability
  | Show
  | Result
  | PartAck
  | Part
  | CopyPart
  | { type: "input_discarded" }
  | Preferences
  | Browsers
  | Pairing
  | Notice
  | Toasted
  | Rung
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

/** Why a page connects: by `itself`, or else because a notification was `tapped`, or because its user opened it. */
function why(itself: boolean, tapped: number | null): { opened: string; notification: number | null } {
  if (itself) {
    return { opened: "itself", notification: null };
  }
  return { opened: tapped === null ? "user" : "notification", notification: tapped };
}

/**
 * The first message of the page `page` once it has signed in. A page that
 * the user opened and that has shown no web view yet says so, and so does
 * one that its user has connect again with Reconnect: they `asked`. Any
 * other connects again by itself, and names the session that it showed
 * last, if it showed any: `shown`. A page that a tap on a notification
 * opened says that in place of `user`, with the number `tapped` that the
 * notification carried. The number proves nothing, and the page learns
 * nothing from it: the web monitor alone knows what it stands for.
 */
export function hello(
  report: Report,
  page: string,
  shown?: { session: string | null },
  asked = false,
  tapped: number | null = null,
): string {
  const itself = asked ? undefined : shown;
  return JSON.stringify({
    type: "hello",
    ...why(itself !== undefined, tapped),
    page,
    session: itself?.session ?? null,
    report,
  });
}
