// What of the session a screen reader is told as it changes (resolution
// #1141, item 24): which one is shown now, whether this web view still
// controls it, and that a prefix waits for its key. The header shows each,
// and is no live region: it changes with every title of a program.
import type { Row, Selection } from "./messages";
import { full } from "./rows";

/** What is said while a prefix waits. */
export const PREFIX = "Prefix. Waiting for its key";

/** What a user takes a session that they come to for. */
const CONTROLLED = "Controlling";

/** The control states that last, in the header's words. While one is asked for, nothing is said: what comes of it is. */
const LASTING: Record<string, string | undefined> = { controlling: CONTROLLED, not_controlling: "Not controlling" };

/** How the web view stands. */
export type Now = {
  rows: readonly Row[] | undefined;
  selection: Selection | undefined;
  /** Whether the user is scrolled back in the session's history. */
  back: boolean;
};

/** What is said of who controls the session of `selection`, if that is to be said. The banner over a history says what it is of. */
function control(selection: Selection, back: boolean): string | undefined {
  return back && selection.view === "live" ? "History" : LASTING[String(selection.control)];
}

/** The row of `session`, once it is there. */
function listed(session: string | null, rows: readonly Row[] | undefined): Row | undefined {
  return rows?.find((one) => one.session === session);
}

export class Following {
  /** The session that was named last. */
  private session: string | null = null;
  /** What its user takes it for. */
  private control = CONTROLLED;
  private waits = false;

  constructor(private readonly says: (text: string) => void) {}

  /** The web view stands as `now` says, and a prefix `waits` or none does. */
  follows({ rows, selection, back }: Now, waits: boolean): void {
    if (selection) {
      this.names(selection.session, rows);
      this.controls(selection, back);
    }
    if (waits && !this.waits) {
      this.says(PREFIX);
    }
    this.waits = waits;
  }

  /** Says what `session` is called when it comes to be shown, once its row is there. */
  private names(session: string | null, rows: readonly Row[] | undefined): void {
    if (session === this.session) {
      return;
    }
    const row = listed(session, rows);
    this.session = row ? session : null;
    this.control = CONTROLLED;
    if (row) {
      // On a line of its own, as in the lists: no title can name another machine.
      this.says([full(row), row.machine].filter(Boolean).join("\n"));
    }
  }

  private controls(selection: Selection, back: boolean): void {
    const now = control(selection, back);
    if (this.session !== null && now !== undefined && now !== this.control) {
      this.control = now;
      this.says(now);
    }
  }
}
