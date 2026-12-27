import type { Row } from "../src/messages";

/** A row of `session` with `rest` in place of what a plain one has. */
export function row(session: string, rest: Partial<Row> = {}): Row {
  const annotations = { name: null, colour: null, note: null };
  const status = { state: "idle", letter: "I", status: "Idle", changed: 5, order: 3 };
  const kept = { delete: "terminate", delete_label: "Terminate and remove", delete_error: null, annotate: null } as const;
  return { session, machine: null, title: null, command: "bash", ...annotations, ...status, ...kept, ...rest };
}
