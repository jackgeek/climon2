// Draws the confirmation of a Delete, a panel over whatever the user asked
// for it in, and hears its two buttons. Which session it is for and what is
// asked of the web monitor is delete.ts's. Cancel is a button that closes
// it, as every other way to close a panel is (sheet.ts).
import { Deletion, aimed } from "./delete";
import { painted } from "./list";
import type { Result, Row } from "./messages";
import { plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

export class DeletePanel {
  private readonly deletion: Deletion;

  /** `send` asks the web monitor for a Delete, and `close` closes this panel, which is on top. */
  constructor(send: (session: string, offer: string) => number, close: () => void, signal: AbortSignal) {
    this.deletion = new Deletion(send);
    element("delete-cancel").addEventListener("click", close, { signal });
    element("delete-confirm").addEventListener(
      "click",
      () => {
        this.deletion.confirms();
        close();
      },
      { signal },
    );
    element("delete-panel").addEventListener(
      "keydown",
      (event) => {
        const to = aimed(event);
        if (to) {
          event.preventDefault();
          element(to).focus();
        }
      },
      { signal },
    );
  }

  /** The user asks to delete the session of `row`. Whether the panel is to open. */
  opens(row: Row | undefined): boolean {
    return this.deletion.opens(row);
  }

  /**
   * Shows what it asks while the sessions are `rows`, or nothing where it is
   * not `open`. Whether it stays open. Once the connection is `lost` it can
   * be read and cancelled, and not confirmed.
   */
  draw(open: boolean, rows: readonly Row[], lost: boolean): boolean {
    if (!open) {
      this.deletion.forgets();
    }
    const asked = this.deletion.asks(rows);
    plain(element("delete-label"), "delete", asked?.label);
    plain(element("delete-machine"), "delete", asked?.machine);
    element("delete-machine").hidden = !asked?.machine;
    plain(element("delete-status"), "delete", asked?.status);
    if (asked) {
      painted(element("delete-status"), asked.state);
    }
    const confirm = element("delete-confirm") as HTMLButtonElement;
    plain(confirm, "delete", asked?.does);
    if (lost && document.activeElement === confirm) {
      // A button that is disabled does not keep the keyboard.
      element("delete-cancel").focus();
    }
    confirm.disabled = lost;
    return open && asked !== undefined;
  }

  /** The sessions that the user deleted and that are gone, now that the sessions are `rows`. Each is told once. */
  done(rows: readonly Row[] | undefined): ReadonlySet<string> {
    return this.deletion.done(rows);
  }

  /** Another connection is there: no Delete that the one before was asked for is answered any more. */
  renews(): void {
    this.deletion.renews();
  }

  /** The web monitor answered a request. What the user is told, if that was a Delete that it refused. */
  answered(result: Result): string | undefined {
    return this.deletion.answered(result);
  }
}
