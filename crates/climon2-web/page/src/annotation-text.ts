// The text of a session's name and note as the user edits it (resolution
// #1138, item 18, with the owner's decision on #1455 that nothing is said of
// a limit; WANN-06 of the web monitor acceptance documents). The limits are a
// session daemon's, and the web monitor holds what it is sent to them again.
//
// What is typed past a limit is not taken, and so is a text of an input
// method that does not fit, once it is done. A paste is cleaned and then cut
// to the longest start that fits. The text is kept exactly as it is typed.
import { type Field, line } from "./search";

/** The annotations that are typed. */
export const TYPED = ["name", "note"] as const;
export type Typed = (typeof TYPED)[number];
/** Any annotation: the colour is chosen, and not typed. */
export type Annotation = Typed | "colour";

const encoder = new TextEncoder();

/** What each may hold: at most `most`, by how much of that a text `takes`, and of a text only what `cleaned` leaves. */
const LIMITS: Record<Typed, { most: number; takes(text: string): number; cleaned(text: string): string }> = {
  // Characters, as Unicode counts them.
  name: { most: 64, takes: (text) => [...text].length, cleaned: line },
  // Bytes of UTF-8. Its lines and tabs stay.
  note: {
    most: 4096,
    takes: (text) => encoder.encode(text).length,
    cleaned: (text) => text.replace(/\r\n?/g, "\n").replace(/[^\P{Cc}\n\t]/gu, ""),
  },
};

/** The longest start of `text`, cut between two characters, that takes no more than `room` of `kind`. */
function start(kind: Typed, text: string, room: number): string {
  let kept = "";
  let left = room;
  for (const character of text) {
    left -= LIMITS[kind].takes(character);
    if (left < 0) {
      break;
    }
    kept += character;
  }
  return kept;
}

/** The text in a field of the page, which is a name or a note. */
export class Entry {
  /** The text, without what was not taken. */
  text = "";

  constructor(
    private readonly kind: Typed,
    private readonly field: Field,
  ) {}

  /** The field is to show `text`, which came from elsewhere. */
  shows(text: string): void {
    this.text = text;
    // Written anew, the same text would lose the place of the cursor.
    if (this.field.value !== text) {
      this.field.value = text;
    }
  }

  /** The browser changed what the field holds, and an input method is not at work on it. */
  changed(): void {
    const { most, takes, cleaned } = LIMITS[this.kind];
    const { value, selectionEnd } = this.field;
    const at = Number(selectionEnd);
    const text = cleaned(value);
    if (takes(text) > most) {
      this.sets(this.text, at - (value.length - this.text.length));
    } else {
      this.sets(text, cleaned(value.slice(0, at)).length);
    }
  }

  /** The user pastes `pasted`. The browser is not to do it: it neither cleans nor cuts. */
  pastes(pasted: string): void {
    const { most, takes, cleaned } = LIMITS[this.kind];
    const { value, selectionStart, selectionEnd } = this.field;
    const before = value.slice(0, Number(selectionStart));
    const after = value.slice(Number(selectionEnd));
    // Half a character of the browser's text is no text to anyone else.
    const added = start(this.kind, cleaned(pasted.toWellFormed()), most - takes(before + after));
    this.sets(before + added + after, before.length + added.length);
  }

  /** The field holds `text`, with the cursor `at`. */
  private sets(text: string, at: number): void {
    this.text = text;
    if (this.field.value !== text) {
      this.field.value = text;
      this.field.setSelectionRange(at, at);
    }
  }
}
