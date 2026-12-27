// The colour of the session whose annotations are edited, and when it is
// saved (resolution #1138, items 19 to 22; WANN-07 of the web monitor
// acceptance documents). Nothing here draws.
//
// A colour is saved the moment it is chosen, so it has no draft. While one is
// not answered no other is sent, and the latest that was chosen waits. A save
// that fails puts the picker back on what is stored, and drops the one that
// waits. So does a lost connection, and a colour that another client stored. Revert chooses the
// colour from when the keyboard came to the picker.
import type { Result } from "./messages";
import type { Colour } from "./swatches";

export class Colouring {
  /** What is stored, and what the session's row said last, which may come after the answer to a save. */
  private stored: Colour = null;
  private heard: Colour = null;
  /** What Revert chooses. */
  private before: Colour = null;
  /** The save that is not answered yet, and the colour that the session has once it is. */
  private asked: { id: number; colour: Colour } | undefined;
  /** The latest colour that was chosen meanwhile. Nothing when there is none: null is a choice. */
  private waiting: Colour | undefined;
  /** Why the last choice was not saved. */
  error: Result["error"] = null;

  /** `save` has the session hold a colour: the request's number. */
  constructor(private readonly save: (colour: Colour) => number) {}

  /** The colour that the picker is on. */
  get now(): Colour {
    if (this.waiting !== undefined) {
      return this.waiting;
    }
    return this.asked ? this.asked.colour : this.stored;
  }

  /** Whether no choice waits, for its turn or for its answer. */
  get saved(): boolean {
    return this.asked === undefined;
  }

  /** What Revert would choose, if that is another colour. */
  get reverted(): Colour | undefined {
    return this.before === this.now ? undefined : this.before;
  }

  /** The picker is for a session that has `colour`. */
  starts(colour: Colour): void {
    this.stored = colour;
    this.heard = colour;
    this.before = colour;
    this.drops();
    this.error = null;
  }

  /** The keyboard came to the picker. */
  enters(): void {
    this.before = this.now;
  }

  /** The user chose `colour`. The one that the picker is on is no choice. */
  chooses(colour: Colour): void {
    if (colour === this.now) {
      return;
    }
    this.error = null;
    if (this.asked) {
      this.waiting = colour;
    } else {
      this.asked = { id: this.save(colour), colour };
    }
  }

  /** The web monitor answered a request. Whether it was a save of a colour, which came to nothing. */
  answered({ id, error }: Result): boolean {
    const { asked, waiting } = this;
    if (id !== asked?.id) {
      return false;
    }
    this.drops();
    this.error = error;
    if (error) {
      return true;
    }
    this.stored = asked.colour;
    if (waiting !== undefined) {
      this.chooses(waiting);
    }
    return false;
  }

  /** The connection is lost, and with it the answer. The choice was not saved, unless the session has that colour when it is told again. */
  loses(): void {
    if (this.asked) {
      this.error = { code: "unavailable", text: null };
    }
    this.drops();
  }

  private drops(): void {
    this.asked = undefined;
    this.waiting = undefined;
  }

  /** The session's row says `colour`. */
  hears(colour: Colour): void {
    if (colour === this.heard) {
      return;
    }
    this.heard = colour;
    const known = [this.stored, this.asked?.colour];
    this.stored = colour;
    if (!known.includes(colour)) {
      this.replaces(colour);
    }
  }

  /** Another client stored `colour`, which takes the place of what the user chose, with no word of it. */
  private replaces(colour: Colour): void {
    this.before = colour;
    this.waiting = undefined;
    this.error = null;
    if (this.asked) {
      // Whichever of the two was stored last, a row that is still to come says so.
      this.asked.colour = colour;
    }
  }
}
