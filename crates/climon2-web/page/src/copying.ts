// What the copy panel holds (resolutions #1137 and #1143, and #1139, items
// LK31 and LK37; WTERM-08 and WLOSS-03 of the web monitor acceptance
// documents): a snapshot of the session that the page shows, and what the
// user is told of it. copy-panel.ts draws it, and plain-text.ts makes the
// text to copy.
//
// A snapshot is of the session and not the user's, so it is held only while
// the panel is open and the page shows that session. It can be read and
// copied while the connection is lost.
import type { Selection, TextRow } from "./messages";
import type { Taken } from "./snapshot";

/** What the user is told of a snapshot that was refused, by the code of the refusal. */
const REFUSED = new Map([
  ["no_room", "No snapshot was taken: the web monitor has no memory left for one."],
  ["too_large", "No snapshot was taken: the screen alone is over the limit."],
  ["busy", "No snapshot was taken: another one is under way."],
]);

/** What the page asks of its connection. */
export type Asks = {
  /** Asks for a snapshot of `session`. */
  takes(session: string): void;
  /** What was asked for is not wanted any more. */
  drops(): void;
};

/** The session of `selection` that can be read on the page, if there is one: live, or its history. */
export function readable(selection: Selection | undefined): string | null {
  return selection && ["live", "history"].includes(selection.view) ? selection.session : null;
}

export class Copying {
  /** The session that the panel is open on. */
  private session: string | null = null;
  private lost = false;
  private taking = false;
  private refused: string | undefined;
  /** The rows of the snapshot, without the blank ones at its end. */
  rows: readonly TextRow[] | undefined;
  /** Whether older history is not in it. */
  older = false;

  constructor(private readonly asks: Asks) {}

  /**
   * The panel is open on `session`, or on none that can be read, or closed.
   * While the connection is `lost` nothing is asked for. A snapshot is taken
   * where there is none, unless the user knows why.
   */
  shows(open: boolean, session: string | null, lost: boolean): void {
    const now = open ? session : null;
    if (now !== this.session) {
      this.discards();
    }
    this.session = now;
    this.lost = lost;
    // What was on its way went with the connection.
    this.taking &&= !lost;
    if (!this.rows && !this.refused) {
      this.takes();
    }
  }

  /** Whether another snapshot can be asked for now. */
  get armed(): boolean {
    return this.wanted !== null;
  }

  /** The session to ask for a snapshot of, if that can be done now. */
  private get wanted(): string | null {
    return this.lost || this.taking ? null : this.session;
  }

  /** Asks for a snapshot, when that can be done now. The one before it stays until the new one is there. */
  takes(): void {
    const { wanted } = this;
    if (wanted !== null) {
      this.taking = true;
      this.refused = undefined;
      this.asks.takes(wanted);
    }
  }

  /** What was asked for last came to `taken`. */
  came(taken: Taken): void {
    this.taking = false;
    if ("refused" in taken) {
      this.refused = REFUSED.get(taken.refused) ?? "No snapshot was taken: the session cannot be read now.";
      return;
    }
    const last = taken.rows.findLastIndex(({ text }) => text !== "");
    this.rows = taken.rows.slice(0, last + 1);
    this.older = taken.older;
  }

  /** What the panel says of it, if there is anything to say. */
  get says(): string {
    if (this.lost) {
      return "Not connected. Refresh works again once connected.";
    }
    if (this.session === null) {
      return "This page shows no session that can be copied.";
    }
    return this.taking ? "Taking a snapshot…" : (this.refused ?? "");
  }

  private discards(): void {
    if (this.taking) {
      this.asks.drops();
    }
    this.taking = false;
    this.refused = undefined;
    this.rows = undefined;
    this.older = false;
  }
}
