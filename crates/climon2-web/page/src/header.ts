// What the header says of the selected session (resolution #1139, item 20).
import type { Preferences, Row, Selection } from "./messages";
import { full } from "./rows";

/** The words of each control state of the web view protocol. */
const CONTROL: Record<string, string | undefined> = {
  controlling: "Controlling",
  not_controlling: "Not controlling",
  acquiring: "Acquiring",
  restoring: "Restoring",
  history: "Read-only",
};

const MODES = { direct: "Direct", prefixed: "Prefixed" };

/** What the header is made from. */
export type Facts = {
  /** The row of the selected session, if one is selected and listed. */
  row: Row | undefined;
  selection: Selection | undefined;
  /** Whether the user is scrolled back in the session's history. */
  back: boolean;
  mode: Preferences["key_mode"];
  /** Why the monitor's latest look for sessions was incomplete, if it was. */
  incomplete: string | null;
};

/** The text of each item of the header, empty for one with nothing to say. */
export type Header = Record<"label" | "status" | "control" | "mode" | "error", string>;

/**
 * The words of the control state of `selection`, none where it has none. A
 * live session's are `History` while the user is `back` in it.
 */
function controlled(selection: Selection | undefined, back: boolean): string {
  if (back && selection?.view === "live") {
    return "History";
  }
  return worded(selection);
}

function worded(selection: Selection | undefined): string {
  return CONTROL[String(selection?.control)] ?? "";
}

/** What the web view draws with the web monitor's words in the session's place or over it. */
const INSTEAD = ["placeholder", "too_large", "history"];

/**
 * What is wrong with the session of `selection`, if something is. What is
 * said in the place of a session is said there: that it is shown elsewhere,
 * with which nothing is wrong, that it is too large, or what its history is of.
 */
function wrong(selection: Selection | undefined): string | null | undefined {
  return INSTEAD.includes(String(selection?.view)) ? null : selection?.message;
}

/** What the header says now. */
export function header({ row, selection, back, mode, incomplete }: Facts): Header {
  const [label, status] = row ? [full(row), row.status] : ["No session selected", ""];
  return {
    label,
    status,
    control: controlled(selection, back),
    mode: MODES[mode],
    // What is wrong with the session comes before what is wrong elsewhere.
    error: wrong(selection) ?? incomplete ?? "",
  };
}
