// The attention jump (WKEY-07; web view protocol, `attention_jump`): one key
// goes to the newest session that needs attention. The web monitor says which
// that is as it is asked, for what the page was told may be past. So the page
// changes nothing until it is answered: only then is it known whether there
// is a session to go to, for which the panels close.
import type { Result } from "./messages";

export class Jump {
  /** The numbers of the requests that wait for their result. */
  private readonly asked = new Set<number>();

  constructor(
    /** Asks the web monitor for the jump, and returns the request's number. */
    private readonly ask: () => number,
    /** The web monitor went to a session. */
    private readonly went: () => void,
  ) {}

  /** The user asks for the jump. */
  asks(): void {
    this.asked.add(this.ask());
  }

  /** Another connection is there: no jump that the one before was asked for is answered any more. */
  renews(): void {
    this.asked.clear();
  }

  /** The web monitor answered a request. What the user is told, if that was a jump that went nowhere. */
  answered({ id, error }: Result): string | undefined {
    if (!this.asked.delete(id)) {
      return undefined;
    }
    if (error) {
      return error.text ?? undefined;
    }
    this.went();
    return undefined;
  }
}
