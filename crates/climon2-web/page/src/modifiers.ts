// The modifiers of the key row, Ctrl, Alt and Shift, which stay down after
// the finger is gone (resolution #241, "Typing and the key row"; WKEY-05 of
// the web monitor acceptance documents). One tap arms a modifier for the
// next key, a second locks it for every key after that, and a third releases
// it. The next key may come from the row, from an on-screen keyboard as text,
// or from a keyboard as a press. The user is told of each release that is not
// a tap of theirs (resolution #1141, item 41).
import { type Chord, joined, written } from "./chords";
import { counts } from "./keys";
import type { Key } from "./typing";

export const MODIFIERS = ["Ctrl", "Alt", "Shift"] as const;
export type Modifier = (typeof MODIFIERS)[number];
/** How a modifier is down: for the next key, or until it is released. */
export type Held = "armed" | "locked";

/** What a tap makes of a modifier that is held so, or not at all. */
const TAPPED: Record<Held | "released", Held | "released"> = { released: "armed", armed: "locked", locked: "released" };

/** Writes several names as one: "Ctrl, Alt and Shift". */
const NAMES = new Intl.ListFormat("en-GB");

export class Modifiers {
  private held: Partial<Record<Modifier, Held | "released">> = {};
  /** Whether the key that a keyboard holds down took what was armed. */
  private joining: boolean | undefined;

  /** `says` tells the user what was released, but for what they released by a tap. */
  constructor(private readonly says: (text: string) => void) {}

  /** How `modifier` is down, if it is. */
  state(modifier: Modifier): Held | undefined {
    const held = this.held[modifier];
    return held === "released" ? undefined : held;
  }

  /** Those that are down. */
  get down(): Modifier[] {
    return MODIFIERS.filter((modifier) => this.state(modifier));
  }

  /** The user tapped `modifier`. */
  tap(modifier: Modifier): void {
    this.held[modifier] = TAPPED[this.state(modifier) ?? "released"];
  }

  /** What the next key is pressed with. What was armed for it is released. */
  takes(): Modifier[] {
    const { down } = this;
    this.drops();
    return down;
  }

  /** Releases what is armed. */
  drops(): void {
    const armed = MODIFIERS.filter((modifier) => this.state(modifier) === "armed");
    for (const modifier of armed) {
      this.held[modifier] = "released";
    }
    this.tells(armed);
  }

  /** Releases all. */
  clears(): void {
    const { down } = this;
    this.held = {};
    this.tells(down);
  }

  private tells(released: Modifier[]): void {
    if (released.length > 0) {
      this.says(`${NAMES.format(released)} released`);
    }
  }

  /**
   * What a keyboard's `press` is with those that are down: a chord, or text
   * to type, which is empty for a key that is used up. Nothing where it goes
   * on as it is: none is down, or it has a Ctrl or an Alt of its own. A key
   * that is held down took what was armed once, and does no more.
   */
  joins(press: Key & Pick<KeyboardEvent, "repeat">): Chord | string | undefined {
    this.joining = press.repeat && this.joining;
    if (!this.waits(press)) {
      return this.joining ? "" : undefined;
    }
    this.joining = true;
    return press.key.length === 1 ? written(press.key, this.takes()) : joined(press, this.takes());
  }

  /** Whether a modifier that is down waits for a key as `press`. */
  private waits(press: Key): boolean {
    return this.down.length > 0 && !press.ctrlKey && !press.altKey && counts(press);
  }
}
