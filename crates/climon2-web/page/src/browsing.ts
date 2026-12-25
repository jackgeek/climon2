// Which rows the large sessions list shows, and which one of them is
// highlighted: the one that Enter chooses. Highlighting chooses nothing by
// itself. The rules are the TUI's (sessions-drawer.md, "Search" and "Live
// updates").
import type { Press } from "./keys";
import type { Row } from "./messages";
import { matches, text } from "./search";

/** The keys that move the highlight: by how many rows, and by how many times what is in sight. */
const STEPS = new Map([
  ["ArrowUp", [-1, 0]],
  ["ArrowDown", [1, 0]],
  ["PageUp", [0, -1]],
  ["PageDown", [0, 1]],
]);

/** The keys that move it to an end of the list. */
const ENDS = new Map([
  ["Home", -Infinity],
  ["End", Infinity],
]);

/**
 * How many rows `press` moves the highlight of a list that shows `page` of
 * them, if it moves it. Home and End move it `toEnds`, where they have no
 * cursor to move.
 */
export function step(press: Press, page: number, toEnds = false): number | undefined {
  const { key, ctrlKey, altKey, metaKey, shiftKey } = press;
  if ([ctrlKey, altKey, metaKey, shiftKey].some(Boolean)) {
    return undefined;
  }
  const [rows, pages] = STEPS.get(key) ?? [];
  if (rows !== undefined) {
    return rows + pages * page;
  }
  return toEnds ? ENDS.get(key) : undefined;
}

/**
 * The session `by` rows from the one of `at` in `rows`, which stops at
 * either end. It is the first row's while the one of `at` is not there, and
 * none's when there are no rows.
 */
export function stepped(rows: Row[], at: string | null, by: number): string | null {
  const from = rows.findIndex(({ session }) => session === at);
  const to = from < 0 ? 0 : Math.max(0, Math.min(from + by, rows.length - 1));
  return rows[to]?.session ?? null;
}

/**
 * The session `by` rows from the one of `at` in `rows`, round either end, as
 * Next session and Previous session go: from none, or one that is gone, the
 * first or the last. None where there is no other.
 */
export function beside(rows: Row[], at: string | null, by: 1 | -1): string | null {
  const from = rows.findIndex(({ session }) => session === at);
  const next = from < 0 ? Math.min(by, 0) : from + by;
  const session = rows[(next + rows.length) % rows.length]?.session ?? null;
  return session === at ? null : session;
}

/**
 * The session whose row takes the highlight of `gone`, which the user
 * deleted, as the sessions `before` came to be `after`: the one at its place
 * now, else the one before it. It is the monitor library's rule (`fallback`
 * in climon2-monitor).
 */
export function heir(before: string[], after: string[], gone: string): string | null {
  return after[before.indexOf(gone)] ?? after.at(-1) ?? null;
}

const named = (rows: Row[]) => rows.map(({ session }) => session);

export class Browsing {
  /** The rows that the search finds, in the monitor's order. */
  listed: Row[] = [];
  /** The session of the highlighted row, if one is. */
  highlighted: string | null = null;
  private rows: Row[] = [];
  private query = "";
  /**
   * A row that was highlighted has gone since the search last changed, and
   * its user did not delete it. No other takes its place, nor does the same
   * one when it comes back.
   */
  private lost = false;

  /** The list opens with `rows`, on that of `selected` if it is one of them, and with no search. */
  open(rows: Row[], selected: string | null): void {
    this.highlighted = selected;
    this.finds(rows, "");
  }

  /** The user changed the search to `query`. */
  search(query: string): void {
    this.finds(this.rows, query);
  }

  /** The sessions are `rows` now. The user deleted those of `deleted`, which are gone. */
  told(rows: Row[], deleted: ReadonlySet<string> = new Set()): void {
    const before = this.listed;
    this.lists(rows, this.query);
    if (this.highlighted !== null && deleted.has(this.highlighted)) {
      this.highlighted = heir(named(before), named(this.listed), this.highlighted);
      return;
    }
    if (this.highlighted === null) {
      this.highlighted = this.lost ? null : this.first();
    } else if (!this.has(this.highlighted)) {
      this.highlighted = null;
      this.lost = true;
    }
  }

  /** The user moved the highlight `by` rows. */
  move(by: number): void {
    this.highlighted = stepped(this.listed, this.highlighted, by);
  }

  /** The user went to the row of `session`. */
  point(session: string): void {
    if (this.has(session)) {
      this.highlighted = session;
    }
  }

  /** The list is closed, and holds nothing of the sessions. */
  close(): void {
    this.open([], null);
  }

  /** A new search keeps the highlight on a row that it finds, and goes to the first otherwise. */
  private finds(rows: Row[], query: string): void {
    this.lists(rows, query);
    this.lost = false;
    if (!this.has(this.highlighted)) {
      this.highlighted = this.first();
    }
  }

  private lists(rows: Row[], query: string): void {
    this.rows = rows;
    this.query = query;
    this.listed = rows.filter((row) => matches(query, text(row)));
  }

  private has(session: string | null): boolean {
    return this.listed.some((row) => row.session === session);
  }

  private first(): string | null {
    return this.listed[0]?.session ?? null;
  }
}
