// The colours of sessions and of statuses, as the page draws them
// (resolution #1139, items 18 and 23; the status table of the web monitor
// acceptance documents).

/** The circle of a session: its colour, and that of the letter in it. */
export type Circle = { fill: string; letter: "black" | "white" };

/**
 * The circle of each session colour, by its token. The letter is black or
 * white, whichever contrasts better: a test works that out for each.
 */
const CIRCLES: Record<string, Circle> = {
  black: { fill: "#000000", letter: "white" },
  red: { fill: "#e06c75", letter: "black" },
  green: { fill: "#98c379", letter: "black" },
  yellow: { fill: "#e5c07b", letter: "black" },
  blue: { fill: "#61afef", letter: "black" },
  magenta: { fill: "#c678dd", letter: "black" },
  cyan: { fill: "#56b6c2", letter: "black" },
  white: { fill: "#abb2bf", letter: "black" },
  "bright-black": { fill: "#5c6370", letter: "white" },
  "bright-red": { fill: "#ff8b94", letter: "black" },
  "bright-green": { fill: "#b5e890", letter: "black" },
  "bright-yellow": { fill: "#ffd98a", letter: "black" },
  "bright-blue": { fill: "#8cc8ff", letter: "black" },
  "bright-magenta": { fill: "#e2a0f5", letter: "black" },
  "bright-cyan": { fill: "#7fdbe6", letter: "black" },
  "bright-white": { fill: "#ffffff", letter: "black" },
};

/** The circle of a session whose colour is `colour`: bright black for one without a colour. */
export function circle(colour: string | null): Circle {
  return CIRCLES[colour ?? "bright-black"];
}

/** What a session's black and bright black are drawn as where they must be seen on a dark ground. */
const SEEN_BLACK = "#969dab";

/** The colour of the edge of a session's row, empty for a session without a colour. */
export function edge(colour: string | null): string {
  if (colour === null) {
    return "";
  }
  return colour === "black" || colour === "bright-black" ? SEEN_BLACK : circle(colour).fill;
}

/** The pill of a status: the colour of its text, and what is behind it. */
export type Pill = { ink: string; ground: string };

/** A status in coloured text. It keeps the ground of the list on a row that is highlighted. */
const text = (ink: string): Pill => ({ ink, ground: "#1c1f26" });

const WHITE = text("#c8ccd6");
const BRIGHT_BLACK = text("#8d94a3");
const RED = text("#d58b91");

/** The pill of each status, by its word in the web view protocol. */
const PILLS: Record<string, Pill> = {
  needs_attention: { ink: "#1b1503", ground: "#d9b45f" },
  acknowledged: text("#6bb8c2"),
  running: { ink: "#a6d3a0", ground: "#223d27" },
  idle: WHITE,
  failed_exit: RED,
  failed_signal: RED,
  succeeded: text("#8fb682"),
  starting: BRIGHT_BLACK,
  awaiting_resources: BRIGHT_BLACK,
  unavailable: RED,
  disconnected: WHITE,
  link_lost: RED,
  on_hold: BRIGHT_BLACK,
  upgrade: text("#c795da"),
  link_disconnected: WHITE,
  dialling: WHITE,
  terminating: RED,
  removing: BRIGHT_BLACK,
  relay_full: BRIGHT_BLACK,
  pair_again: WHITE,
};

/** The pill of the status that the web view protocol calls `state`. */
export function pill(state: string): Pill {
  return PILLS[state];
}

/** The colour of the text of the status `state`, empty for one that the page does not know. */
export function ink(state: string | null): string {
  const known: Pill | undefined = PILLS[String(state)];
  return known?.ink ?? "";
}
