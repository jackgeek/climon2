// The pastes of one connection (web view protocol, `paste`, `part`,
// `part_ack`): the request that says for which session and picture a paste
// is, and then its text in parts. The web monitor makes the session's bytes
// of it, and the monitor library brackets them as the program asked.
//
// A paste that cannot be made is refused here, before anything of it is
// sent, and the user is told why. While the parts of one still have to go,
// what the user types goes nowhere, and that is said too: it would reach
// the session before the paste, and nothing is kept to be sent later.
import type { PartAck, Result } from "./messages";
import { Run, bytes } from "./parts";

/** The most bytes of a paste's text, 1 MiB. The web monitor takes no more either. */
const PASTE_MOST = 1_048_576;

/** What a paste is for: the picture that the user saw. */
export type Seen = { session: string; restoration: number };

export class Pasting {
  /** The paste under way. One that has all gone is let go of, with its text. */
  private run: Run | undefined;
  /** The requests that are not answered yet. */
  private readonly asked = new Set<number>();

  constructor(
    private readonly send: (message: string) => void,
    /** The number of the connection's next request. */
    private readonly number: () => number,
    /** Tells the user `text`. */
    private readonly say: (text: string) => void,
  ) {}

  /** Whether the user may type now. When not, they are told so. */
  types(): boolean {
    const under = this.under();
    if (under) {
      this.say("Input not sent: a paste is under way");
    }
    return !under;
  }

  /** Whether `text` can be pasted now. When not, the user is told why. */
  takes(text: string): boolean {
    if (this.under()) {
      this.say("Paste not sent: another paste is under way");
      return false;
    }
    const fits = bytes(text) <= PASTE_MOST;
    if (!fits) {
      this.say("Paste not sent: it is over the limit of 1 MiB");
    }
    return fits;
  }

  /** The user pasted `text` into the picture `seen`. */
  pastes(seen: Seen, text: string): void {
    // Half a character of the browser's text is no text to anyone else.
    const whole = text.toWellFormed();
    if (this.takes(whole)) {
      const id = this.number();
      this.asked.add(id);
      this.send(JSON.stringify({ type: "paste", id, ...seen }));
      this.keeps(new Run(this.send, id, whole));
    }
  }

  /** The web monitor took parts of the paste under way. */
  acknowledged({ number }: PartAck): void {
    this.run?.acknowledges(number);
    this.keeps(this.run);
  }

  /** A request was answered. When it is a paste that was refused, the user is told. */
  answered({ id, error }: Result): void {
    if (this.asked.delete(id) && error) {
      this.say("Paste not sent: the session takes no paste now");
    }
  }

  /** Holds `run` while parts of it still have to go. */
  private keeps(run: Run | undefined): void {
    this.run = run?.sent ? undefined : run;
  }

  private under(): boolean {
    return this.run !== undefined;
  }
}
