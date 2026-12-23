import type { Row } from "../src/messages";

/** A row of `session` with `rest` in place of what a plain one has. */
export function row(session: string, rest: Partial<Row> = {}): Row {
  const plain = { name: null, title: null, command: "bash", status: "Idle", changed: 5, order: 3 };
  return { session, ...plain, ...rest };
}
