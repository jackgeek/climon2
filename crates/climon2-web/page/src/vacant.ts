// What a web view says in the place of a session when there is nothing of
// one to draw (WSEL-10; resolution #1137, "Monitor states and exit"): while
// the monitor starts, with no session selected, and for a session that has
// no terminal content. The words are the terminal monitor's. There is
// nothing here for the user to press: the ways to the sessions are beside it.
//
// It also says that there is too little room for any session (WTERM-09). That
// lies over whatever else stands there, as in the terminal monitor.
//
// The sessions list may lie over that place, on a phone from the start. So
// it says what the list lacks as well.
import type { Monitor, Row, Selection } from "./messages";
import { undirected } from "./supplied";

/** What the web monitor told of what there is to show. */
export type Known = {
  selection: Selection | undefined;
  /** The listed sessions, once they were told. */
  rows: Row[] | undefined;
  /** How far the monitor's start has come, until it is over. */
  starting: Monitor["starting"];
  /** Whether there is too little room for a session. */
  small: boolean;
  /** Why the monitor's latest look for sessions was incomplete, if it was. */
  incomplete: string | null;
};

/** What is said of a list that may lack sessions, for the reason `why`. */
export function incompletely(why: string | null): string | null {
  return why === null ? null : `Discovery incomplete: ${undirected(why)}`;
}

/** The words that there are, in their order. */
function said(...lines: (string | null)[]): string[] {
  return lines.filter((line) => line !== null);
}

/** What the monitor says of the sessions in `rows` before one is selected, but `idle` when there is nothing to say of them. */
function gathered(rows: Row[], starting: Monitor["starting"], idle: string | null): string | null {
  if (starting) {
    const { total, ready } = starting;
    return `Connecting to ${total} ${total === 1 ? "session" : "sessions"} (${ready} ready)`;
  }
  return rows.length === 0 ? "No sessions to show." : idle;
}

/** The lines where no session is selected. None before the sessions were told. */
function unselected({ rows, starting, incomplete }: Known): string[] {
  return rows ? said(gathered(rows, starting, "No session selected."), incompletely(incomplete)) : [];
}

/** The lines in the place of the session. None where something else stands there, and before the page was told. */
export function vacant(known: Known): string[] {
  const { selection, small } = known;
  if (small) {
    return ["Terminal too small"];
  }
  if (!selection) {
    return [];
  }
  if (selection.view === "empty") {
    return said("No terminal content is available.", selection.message);
  }
  return selection.view === "none" ? unselected(known) : [];
}

/** What the sessions list says of the sessions that it does not have, empty when it has them all. */
export function unlisted({ rows, starting, incomplete }: Omit<Known, "selection" | "small">): string {
  return rows ? said(gathered(rows, starting, null), incompletely(incomplete)).join(" ") : "";
}
