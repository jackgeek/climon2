// The confirmation of a Delete (WSEL-11; stories 81 and 82; resolution
// #1137): which session it is for, what it says will happen, and what the
// web monitor is asked for once the user confirms.
//
// It keeps to the session that it was opened for, however the rows are
// reordered, and to what it offered then. The name and the status that it
// shows are the session's as they are now, so the user sees that the session
// changed. The request carries what was offered, and the web monitor refuses
// it when it would do something else now. It is asked for once, however often
// the user presses, and a request is never sent again: what was not confirmed
// before a connection was lost, or not heard, is not done later.
import type { Result, Row } from "./messages";
import { full } from "./rows";
import type { Field } from "./search";
import { type Key, isTaken } from "./typing";

/** What the confirmation shows. */
export type Asked = {
  /** The name and title of the session. */
  label: string;
  machine: string | null;
  state: string;
  status: string;
  /** What the button that confirms it says, in the web monitor's words. */
  does: string | null;
};

/** What the user is told of a Delete that the web monitor refused, by the protocol's codes. */
const REFUSED: Record<string, string | undefined> = {
  conflict: "Not deleted: the session has changed",
  gone: "Not deleted: the session is gone already",
};

/** Where the keys go in a confirmation: Cancel is the first of the two. */
const AIMS = new Map([
  ["ArrowLeft", "cancel"],
  ["ArrowRight", "confirm"],
]);

/** Whether `press` is a key by itself, and the page's to read. */
function alone(press: Key): boolean {
  const { ctrlKey, altKey, metaKey, shiftKey } = press;
  return !isTaken(press) && ![ctrlKey, altKey, metaKey, shiftKey].some(Boolean);
}

/** The ID of the button that `press` goes to in the confirmation `panel`, if it goes to one. */
export function aimed(press: Key, panel = "delete"): string | undefined {
  const to = alone(press) ? AIMS.get(press.key) : undefined;
  return to && `${panel}-${to}`;
}

/**
 * Whether `press`, in a list of sessions, asks to delete the highlighted one.
 * In the search `field` it edits the search while there is something to take
 * away: text that is selected, or that follows the cursor.
 */
export function deletes(press: Key, field?: Pick<Field, "value" | "selectionStart">): boolean {
  const follows = field?.value.slice(Number(field.selectionStart)) ?? "";
  return alone(press) && press.key === "Delete" && follows === "";
}

/** Whether a Delete of `row` can be asked for: it is listed, and none is under way. */
function offers(row: Row | undefined): row is Row {
  return row !== undefined && row.delete !== "pending";
}

export class Deletion {
  /** The row that the open confirmation is for, as it was when that opened. */
  private row: Row | undefined;
  /** The session of each request that the web monitor has not answered. */
  private readonly waiting = new Map<number, string>();
  /** The sessions that the user deleted and that are listed still, as far as is known. */
  private readonly confirmed = new Set<string>();

  /** `send` asks the web monitor for a Delete of a session, as what was offered, and returns the request's number. */
  constructor(private readonly send: (session: string, offer: string) => number) {}

  /** The user asks to delete the session of `row`. Whether there is a confirmation of it to show. */
  opens(row: Row | undefined): boolean {
    const opens = offers(row);
    if (opens) {
      this.row = row;
    }
    return opens;
  }

  /** What the confirmation shows while the sessions are `rows`. None once it is over. */
  asks(rows: readonly Row[]): Asked | undefined {
    const { row } = this;
    const now = rows.find(({ session }) => session === row?.session);
    if (!row || !offers(now)) {
      return undefined;
    }
    const { machine, state, status } = now;
    return { label: full(now), machine, state, status, does: row.delete_label };
  }

  /** The user confirmed what is shown. That is asked for once. */
  confirms(): void {
    const { row } = this;
    this.forgets();
    if (row) {
      this.waiting.set(this.send(row.session, row.delete), row.session);
      this.confirmed.add(row.session);
    }
  }

  /**
   * The sessions that the user deleted and that are gone, now that the
   * sessions are `rows`. Each is told once. None is known to be gone while a
   * connection has told no sessions.
   */
  done(rows: readonly Row[] | undefined): ReadonlySet<string> {
    if (!rows) {
      return new Set();
    }
    const gone = new Set(this.confirmed);
    for (const { session } of rows) {
      gone.delete(session);
    }
    for (const session of gone) {
      this.confirmed.delete(session);
    }
    return gone;
  }

  /** The confirmation is closed. */
  forgets(): void {
    this.row = undefined;
  }

  /** Another connection is there, which numbers its requests anew: what the one before did not answer, it never will. */
  renews(): void {
    this.waiting.clear();
  }

  /** The web monitor answered a request. What the user is told, if that was a Delete that it refused. */
  answered({ id, error }: Result): string | undefined {
    const session = this.waiting.get(id);
    this.waiting.delete(id);
    if (session === undefined || !error) {
      return undefined;
    }
    this.confirmed.delete(session);
    return REFUSED[error.code] ?? "The session was not deleted";
  }
}
