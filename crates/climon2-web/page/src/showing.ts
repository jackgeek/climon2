// The session the web view shows (web view protocol, `session_select`,
// `selection`, `show`, `ack` and Terminal bytes; ADR 0012). The web monitor
// decides everything about it: which session is drawn, at what size, and
// which input reaches it. The page draws what it is sent, says how much of
// it it drew, and says of all input on which picture it was made.
//
// The emulator that draws comes to things in its own time, one after the
// other. So what the user sees may be the picture of an earlier `show` than
// the latest one, and input counts for the picture that is seen.
import type { Bytes } from "./bytes";
import type { Result, Selection, Show } from "./messages";
import { pasting } from "./pasting";
import { type Kind, typed } from "./typed";

/** What draws a session. It does what it is asked in order, each in its own time. */
export type Screen = {
  /** Begins a blank picture of `columns` by `rows`, and calls `begun` once it is there. */
  begin(columns: number, rows: number, begun: () => void): void;
  /** Draws `bytes` into the picture, and calls `drawn` once it has. */
  draw(bytes: Uint8Array, drawn: () => void): void;
  /** Leaves nothing of the picture. */
  blank(): void;
};

const NOTHING = new Uint8Array();

/** What one `show` brought. */
type Picture = {
  number: number;
  session: string;
  /** How many bytes came for it. */
  came: number;
  /** Its session is not the web view's to draw any more. */
  over: boolean;
};

/** The session of one connection's web view. */
export class Showing {
  /** The number of the last request. */
  private requested = 0;
  /** The latest `show`, once there was one. */
  private latest: Picture | undefined;
  /** The picture that the screen shows, once it shows one. */
  private seen: Picture | undefined;

  constructor(
    private readonly send: (message: string | Bytes) => void,
    private readonly screen: Screen,
  ) {}

  /** The user chose `session`. */
  select(session: string): void {
    this.requested += 1;
    this.send(JSON.stringify({ type: "session_select", id: this.requested, session }));
  }

  /**
   * Takes `message`. A refused `session_select` changes nothing, and one that
   * was not is followed by its `selection`, so a `result` asks for nothing.
   */
  told(message: Selection | Show | Result): void {
    if (message.type === "selection") {
      this.selected(message);
    } else if (message.type === "show") {
      this.shown(message);
    }
  }

  /**
   * What the web view shows changed. A picture of a session that is not its
   * live session is no longer drawn.
   */
  private selected({ session, view }: Selection): void {
    const { latest } = this;
    if (latest && !latest.over && !(view === "live" && session === latest.session)) {
      latest.over = true;
      this.screen.blank();
    }
  }

  private shown({ restoration, session, columns, rows }: Show): void {
    const picture = { number: restoration, session, came: 0, over: false };
    this.latest = picture;
    this.screen.begin(columns, rows, () => {
      this.seen = picture;
      this.acknowledge(picture, 0);
    });
  }

  /** Everything up to the first `bytes` of `picture` is drawn: of the latest `show`, that is said. */
  private acknowledge(picture: Picture, bytes: number): void {
    if (picture === this.latest) {
      this.send(JSON.stringify({ type: "ack", restoration: picture.number, bytes }));
    }
  }

  /**
   * Terminal bytes came: they are the latest `show`'s, and are acknowledged
   * as soon as they are drawn, unless another `show` came meanwhile. Those
   * of a picture that is over are acknowledged in their turn and not drawn:
   * the web monitor may send nothing more until they are. False before the
   * first `show`, when none may come.
   */
  bytes(data: Uint8Array): boolean {
    const { latest } = this;
    if (!latest) {
      return false;
    }
    latest.came += data.length;
    const { came } = latest;
    this.screen.draw(latest.over ? NOTHING : data, () => this.acknowledge(latest, came));
    return true;
  }

  /** The user made `input` on what the screen shows: it goes nowhere when that is no session. */
  typed(kind: Kind, input: Uint8Array): void {
    const { seen } = this;
    if (seen && !seen.over) {
      this.send(typed(seen.number, kind, input));
    }
  }
  /** The user pasted `text` into what the screen shows: it goes nowhere when that is no session. */
  pasted(text: string): void {
    const { seen } = this;
    if (seen && !seen.over) {
      this.requested += 1;
      const { number: restoration, session } = seen;
      for (const message of pasting({ id: this.requested, session, restoration }, text)) {
        this.send(message);
      }
    }
  }
}
