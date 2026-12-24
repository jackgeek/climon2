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

/** What a row is called: its name, else its title, else its command. */
export function label(row: Row): string {
  return row.name ?? row.title ?? row.command;
}

/** What a session is called in full: `name • title` when it has both. */
export function full(row: Row): string {
  return row.name !== null && row.title !== null ? `${row.name} • ${row.title}` : label(row);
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
