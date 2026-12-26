// The snapshots that the page takes of its session on one connection (web
// view protocol, `snapshot_take`, `part`, `part_ack`): the screen and
// history as plain text, in parts, of which each but the last is
// acknowledged. Nothing of one is used before its `result` came.
//
// The web monitor sends one at a time. One that nobody wants any more, for
// its panel was closed, still comes to its end: its parts are acknowledged
// and not kept, and the next is asked for after it.
import type { Copied, Part, Result, TextRow } from "./messages";

/** A snapshot, or the code of why there is none. */
export type Taken = { rows: TextRow[]; older: boolean } | { refused: string };

/** What `result`, the answer to a request, comes to with the `rows` that came. */
function taken(result: Result, rows: TextRow[]): Taken {
  return result.error ? { refused: result.error.code } : { rows, older: (result as Copied).older_omitted };
}

export class Snapshots {
  /** The request under way, with the rows that came of it. None are kept once nobody wants it. */
  private run: { id: number; rows: TextRow[] | undefined } | undefined;
  /** The session to ask for once the request under way is answered. */
  private next: string | undefined;

  constructor(
    /** Sends a request, and returns its number. */
    private readonly make: (type: string, fields: object) => number,
    private readonly send: (message: string) => void,
    /** What the last one that was asked for came to. */
    private readonly done: (taken: Taken) => void,
  ) {}

  /** Asks for a snapshot of `session`, once one under way, which was dropped, is answered. */
  takes(session: string): void {
    if (this.run) {
      this.next = session;
    } else {
      this.run = { id: this.make("snapshot_take", { session }), rows: [] };
    }
  }

  /** Nobody wants what was asked for. */
  drops(): void {
    this.next = undefined;
    if (this.run) {
      this.run.rows = undefined;
    }
  }

  /** The connection is lost, and nothing more comes. */
  loses(): void {
    this.run = undefined;
    this.next = undefined;
  }

  /** A part of the one under way came. */
  came({ id, number, rows, last }: Part): void {
    this.run?.rows?.push(...rows);
    if (!last) {
      this.send(JSON.stringify({ type: "part_ack", id, number }));
    }
  }

  /** A request was answered. */
  answered(result: Result): void {
    if (this.run?.id !== result.id) {
      return;
    }
    const { run, next } = this;
    this.loses();
    if (next !== undefined) {
      this.takes(next);
    } else if (run.rows) {
      this.done(taken(result, run.rows));
    }
  }
}
