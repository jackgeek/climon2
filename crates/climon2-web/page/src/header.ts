// What the header and the status strip say of the selected session
// (resolution #1139, item 20; #1137, "What replaces the status drawer and bar").
import type { Kind } from "./fit";
import type { Preferences, Row, Selection } from "./messages";
import type { Relay } from "./relays";
import { trouble } from "./relays";
import { full } from "./rows";
import { incompletely } from "./vacant";

/** The words of each control state of the web view protocol. */
const CONTROL: Record<string, string | undefined> = {
  controlling: "Controlling",
  not_controlling: "Not controlling",
  acquiring: "Acquiring",
  restoring: "Restoring",
  history: "Read-only",
};

/** The words of each key mode. */
export const MODES = { direct: "Direct", prefixed: "Prefixed" };

/** What the header is made from. */
export type Facts = {
  /** The row of the selected session, if one is selected and listed. */
  row: Row | undefined;
  selection: Selection | undefined;
  /** Whether Snapshot mode is on. */
  snapshot: boolean;
  /** Whether the user is scrolled back in the session's history. */
  back: boolean;
  mode: Preferences["key_mode"];
  /** Whether a prefix waits for the key after it. */
  waits: boolean;
  /** Why the monitor's latest look for sessions was incomplete, if it was. */
  incomplete: string | null;
  /** The relays that the monitor remembers. */
  relays: Relay[];
  /** Whether changes to the relays are not followed. */
  unfollowed: boolean;
  /** The key of the palette, where it is to be named. */
  hint: string;
};

/** The text of each status item, empty for one with nothing to say. */
export type Texts = Record<Kind, string>;

/**
 * The words of the control state of `selection`, none where it has none. A
 * live session's are `History` while the user is `back` in it, and in
 * Snapshot mode they say that.
 */
function controlled({ selection, back, snapshot }: Pick<Facts, "selection" | "back" | "snapshot">): string {
  if (snapshot) {
    return "Snapshot";
  }
  if (back && selection?.view === "live") {
    return "History";
  }
  return worded(selection);
}

function worded(selection: Selection | undefined): string {
  return CONTROL[String(selection?.control)] ?? "";
}

/** What the web view draws with the web monitor's words in the session's place or over it. */
const INSTEAD = ["placeholder", "too_large", "history", "empty"];

/** What is wrong with the selected session, if something is: first that a Delete of it failed. */
function wrong({ row, selection }: Pick<Facts, "row" | "selection">): string | null | undefined {
  return row?.delete_error ?? told(selection);
}

/**
 * What the web monitor says is wrong with the session of `selection`, if
 * something is. What is said in the place of a session is said there: that it
 * is shown elsewhere, with which nothing is wrong, that it is too large,
 * what its history is of, or that it has no content.
 */
function told(selection: Selection | undefined): string | null | undefined {
  return INSTEAD.includes(String(selection?.view)) ? null : selection?.message;
}

/** What is wrong with the session of `row`, as far as the web view knows: of one that is not selected, that a Delete of it failed. */
export function fault(row: Row, selection: Selection | undefined): string | null {
  const selected = row.session === selection?.session ? selection : undefined;
  return wrong({ row, selection: selected }) ?? null;
}

/** What is wrong with the list, if something is. With no session selected it is said in the place of one (vacant.ts). */
function lacking({ selection, incomplete }: Facts): string | null {
  return selection?.view === "none" ? null : incompletely(incomplete);
}

/** The cue that a prefix waits, in either row: it is no item of a list, and gives way to nothing. */
export function cue({ mode, waits }: Pick<Facts, "mode" | "waits">): string {
  return waits ? `${MODES[mode]} · prefix…` : "";
}

/**
 * What the header says now. Its links slot is drawn apart from its items
 * (relays.ts).
 */
export function header(facts: Facts): Texts {
  const { row, mode, waits } = facts;
  const [label, status] = row ? [full(row), row.status] : ["No session selected", ""];
  return {
    label,
    status,
    control: controlled(facts),
    // The cue stands in its place meanwhile.
    key_mode: waits ? "" : MODES[mode],
    // What is wrong with the session comes before what is wrong elsewhere.
    error: wrong(facts) ?? lacking(facts) ?? "",
    links: "",
    palette_hint: facts.hint,
  };
}

/**
 * What the strip of the phone layout says now: no control state while all is
 * as it should be, and one mark for the relays while a link is down.
 */
export function strip(facts: Facts): Texts {
  const texts = header(facts);
  return {
    ...texts,
    control: texts.control === CONTROL.controlling ? "" : texts.control,
    links: trouble(facts.relays, facts.unfollowed)?.text ?? "",
  };
}
