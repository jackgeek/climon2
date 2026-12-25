// The sessions the page lists: what the web monitor's `sessions` messages
// came to, in the monitor's order.
import type { Row, Sessions } from "./messages";

/** A session reference as its session ID and, before it, its relay if any. */
function parts(session: string): [id: string, relay: string] {
  const at = session.indexOf("/") + 1;
  return [session.slice(at), session.slice(0, at)];
}

function compared(one: string, other: string): number {
  return Number(one > other) - Number(one < other);
}

/**
 * The monitor's order: by group, then the newest change first, then by
 * session ID. Sessions of one ID on several machines follow by machine, this
 * one first.
 */
export function inOrder(one: Row, other: Row): number {
  const [id, relay] = parts(one.session);
  const [otherId, otherRelay] = parts(other.session);
  return (
    one.order - other.order ||
    other.changed - one.changed ||
    compared(id, otherId) ||
    compared(relay, otherRelay)
  );
}

/** The title of a session, or its command while it has none. */
export function titled(row: Row): string {
  return row.title ?? row.command;
}

/** What a row is called: its name, else its title, else its command. */
export function label(row: Row): string {
  return row.name ?? titled(row);
}

/** What a session is called in full: `name • title` when it has both. */
export function full(row: Row): string {
  return row.name !== null && row.title !== null ? `${row.name} • ${row.title}` : label(row);
}

/** One text of a drawn row, and what it is of the session. */
export type Cell = { kind: "name" | "title" | "machine" | "status" | "error"; text: string };

/** The title of a session under its name. An unnamed one is called by its title on the first line. */
function under(row: Row): Cell {
  return { kind: "title", text: row.name === null ? "" : titled(row) };
}

/**
 * A session's row of two lines, whatever the session has. What is `wrong`
 * with it, if it is told, stands in the place of its title, so that the row
 * is as high as the others.
 */
export function lines(row: Row, wrong: string | null = null): Cell[][] {
  return [
    [
      { kind: "name", text: label(row) },
      { kind: "status", text: row.status },
    ],
    [
      wrong === null ? under(row) : { kind: "error", text: wrong },
      { kind: "machine", text: row.machine ?? "" },
    ],
  ];
}

/** A session's row in the large list: one line of four columns. */
export function columns(row: Row): Cell[][] {
  return [
    [
      { kind: "name", text: row.name ?? "" },
      { kind: "title", text: titled(row) },
      { kind: "machine", text: row.machine ?? "" },
      { kind: "status", text: row.status },
    ],
  ];
}

/** The rows of one connection. */
export class Rows {
  private readonly rows = new Map<string, Row>();

  /** Takes what `message` says is new, changed or gone. */
  take(message: Sessions): void {
    for (const session of message.gone) {
      this.rows.delete(session);
    }
    for (const row of message.rows) {
      this.rows.set(row.session, row);
    }
  }

  /** Every row, in the monitor's order. */
  listed(): Row[] {
    return [...this.rows.values()].sort(inOrder);
  }
}
