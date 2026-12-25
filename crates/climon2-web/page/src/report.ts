// What the page says of how it presents its session (web view protocol,
// `report`): when something of it changes, and never the same twice in a
// row.
import type { Report, Size } from "./messages";

/**
 * The least room for a terminal, in cells (resolution #1137, WTERM-09). What
 * is smaller is no room: the page then reports none.
 */
const LEAST: Size = { columns: 5, rows: 3 };

/** The largest size a session can have. */
const MOST: Size = { columns: 500, rows: 200 };

/**
 * The size to report where `fitted` cells fit, as the fit addon measured
 * them: the largest a session can have there. Null when there is no room for
 * a terminal, and when nothing could be measured.
 */
export function room(fitted: { cols: number; rows: number } | undefined): Size | null {
  // What could not be measured is no number, and is not at least anything.
  if (!fitted || !(fitted.cols >= LEAST.columns && fitted.rows >= LEAST.rows)) {
    return null;
  }
  return {
    columns: Math.min(fitted.cols, MOST.columns),
    rows: Math.min(fitted.rows, MOST.rows),
  };
}

/** Whether there is too little room for a terminal where `fitted` cells fit. What could not be measured is not said to be too small. */
export function tooSmall(fitted: { cols: number; rows: number } | undefined): boolean {
  return fitted !== undefined && (fitted.cols < LEAST.columns || fitted.rows < LEAST.rows);
}

/** What the browser, the layout and the terminal say of the page. */
export type Seen = Omit<Report, "highlighted">;

/** The report of a page that is `seen` so, with how much of its session shows as viewing.ts has it. One with no room for a terminal shows no session. */
export function reported(seen: Seen): Report {
  return { ...seen, presence: seen.size ? seen.presence : "covered", highlighted: null };
}

/** The reports of one connection, of which `hello` carried the first. */
export class Reports {
  private last: string;

  constructor(
    first: Report,
    private readonly send: (message: string) => void,
  ) {
    this.last = JSON.stringify(first);
  }

  /** The page presents its session as `report` says: sent when that is news. */
  now(report: Report): void {
    if (JSON.stringify(report) !== this.last) {
      this.again(report);
    }
  }

  /** Sends `report` though it may be what was said last: the web monitor is to look at the page anew. */
  again(report: Report): void {
    this.last = JSON.stringify(report);
    this.send(JSON.stringify({ type: "report", ...report }));
  }
}
