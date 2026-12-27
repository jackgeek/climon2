// The session the web view shows (web view protocol, `selection`,
// `show`, `ack` and Terminal bytes; ADR 0012). The web monitor
// decides everything about it: which session is drawn, at what size, and
// which input reaches it. The page draws what it is sent, says how much of
// it it drew, and says of all input on which picture it was made.
//
// The emulator that draws comes to things in its own time, one after the
// other. So what the user sees may be the picture of an earlier `show` than
// the latest one, and input counts for the picture that is seen.
import type { Bytes } from "./bytes";
import type { Selection, Show } from "./messages";
import type { Pasting } from "./pasting";
import { type Kind, typed } from "./typed";

/** What draws a session. It does what it is asked in order, each in its own time. */
export type Screen = {
  /** Begins a blank picture of `columns` by `rows`, and calls `begun` once it is there. */
  begin(columns: number, rows: number, begun: () => void): void;
  /** Draws `bytes` into the picture, and calls `drawn` once it has. */
  draw(bytes: Uint8Array, drawn: () => void): void;
  /** Leaves nothing of the picture. */
  blank(): void;
  /** Whether it is `frozen`: no input is taken there. */
  freeze(frozen: boolean): void;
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

/** Whether the picture of a session that was shown as `before` is one of it as `view` too. */
function continues(before: Selection["view"] | undefined, view: Selection["view"]): boolean {
  return view === "history" || (view === "live" && before !== "history");
}

/** The session of one connection's web view. */
export class Showing {
  /** The latest `show`, once there was one. */
  private latest: Picture | undefined;
  /** The picture that the screen shows, once it shows one. */
  private seen: Picture | undefined;
  /** What the web view shows, once it was told. */
  private view: Selection["view"] | undefined;

  constructor(
    private readonly send: (message: string | Bytes) => void,
    private readonly screen: Screen,
    private readonly pasting: Pick<Pasting, "types" | "pastes">,
    /** Whether the screen still has the picture of a connection that was lost. It takes no input before it has one of this. */
    private stale = false,
    /** Whether the page has too little room for a session. No input is taken then. */
    private small = false,
  ) {}

  /** The page has room for a session or not. The picture stays as it is. */
  fits(fits: boolean): void {
    this.small = !fits;
    this.freezes();
  }

  /** Takes `message`. */
  told(message: Selection | Show): void {
    if (message.type === "selection") {
      this.selected(message);
    } else {
      this.shown(message);
    }
  }

  /**
   * What the web view shows changed. The picture of its live session stays
   * as that session's history. Any other picture is no longer drawn, and so
   * is one of history once its session is live again.
   */
  private selected({ session, view }: Selection): void {
    const { latest, view: before } = this;
    this.view = view;
    this.freezes();
    if (latest && !latest.over && !(session === latest.session && continues(before, view))) {
      latest.over = true;
      this.screen.blank();
    }
  }

  /** Whether a picture of this connection has begun, in the place of any before. */
  get began(): boolean {
    return this.latest !== undefined;
  }

  private freezes(): void {
    this.screen.freeze(this.stale || this.small || this.view === "history");
  }

  private shown({ restoration, session, columns, rows }: Show): void {
    const picture = { number: restoration, session, came: 0, over: false };
    this.latest = picture;
    this.screen.begin(columns, rows, () => {
      this.seen = picture;
      this.stale = false;
      this.freezes();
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

  /** The picture that the screen shows, when input may be for its session. */
  private get driven(): Picture | undefined {
    const { seen } = this;
    return seen && !seen.over && !this.small && this.view !== "history" ? seen : undefined;
  }

  /**
   * The user made `input` on what the screen shows. It goes nowhere when
   * that is no session or only what was kept of one, with too little room
   * for one, or in the middle of a paste.
   */
  typed(kind: Kind, input: Uint8Array): void {
    const seen = this.driven;
    if (seen && this.pasting.types()) {
      this.send(typed(seen.number, kind, input));
    }
  }

  /** The user pressed Ctrl+Break on what the screen shows: it goes where a key typed now goes, and nowhere else. */
  breaks(): void {
    const seen = this.driven;
    if (seen && this.pasting.types()) {
      this.send(JSON.stringify({ type: "break", restoration: seen.number }));
    }
  }

  /** Whether what the user does now is for a session: its live picture is on the screen, which has room for it. */
  get drives(): boolean {
    return this.driven !== undefined;
  }

  /** The user pasted `text` into what the screen shows: it goes nowhere where typing does not. */
  pasted(text: string): void {
    const seen = this.driven;
    if (seen) {
      this.pasting.pastes({ session: seen.session, restoration: seen.number }, text);
    }
  }
}
