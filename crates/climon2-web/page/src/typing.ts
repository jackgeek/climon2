// What the user types, where no key says it: an input method, an on-screen
// keyboard, a dead key or an emoji panel changes the text of the field that
// has the keyboard focus. A key that a keyboard sends by itself is xterm.js's
// to read, in the terminal's modes.
//
// The field holds the text that was typed so since the last key that the
// terminal read. After each change, what differs from what was sent before is
// sent: a DEL for each character that is gone, as the Backspace key sends it,
// and then the new text. So a keyboard that corrects a word, or takes one up
// again, corrects it in the session. A text that is still being composed is
// sent when it is done, and not before.

/** The field, as far as it is read and changed here. */
export type Field = Pick<HTMLTextAreaElement, "value" | "selectionStart" | "selectionEnd">;
/** A key, as the browser tells of it. */
export type Key = Pick<
  KeyboardEvent,
  "key" | "keyCode" | "isComposing" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey"
>;

/** What the Backspace key sends. */
const DEL = "\x7f";
/** The key code of a key that an input method took (UI Events, "keyCode"). */
const TAKEN = 229;
/** The key code of the V key, whatever letter the layout has on it. */
const V = 86;
/** A character with the marks on it, and the joiner after it: a program takes back all of it at once. */
const CHARACTER = /.[\p{M}\u200d]*/gsu;

const characters = (text: string): string[] => text.match(CHARACTER) ?? [];

export class Typing {
  /** What the field held when all of it had been sent. */
  private held = "";
  /** Whether a text is being composed, and not sent yet. */
  composing = false;
  /** A dead key was pressed, and no character since. */
  private dead = false;
  /** Whether the terminal sent the key that was pressed last: then it is not for the field. */
  taken = false;

  constructor(
    private readonly field: Field,
    private readonly send: (text: string) => void,
    private readonly mac: boolean,
    /** Whether the next character is a key, as after a tap on Ctrl in the key row. */
    private readonly awaits: () => boolean,
  ) {}

  /**
   * `key` was pressed. Whether the terminal is to read it: not one that an
   * input method took, nor one that only changes what the next key gives,
   * nor the one by which the browser pastes.
   * The character after a dead key is read once the browser has made it.
   */
  pressed(key: Key): boolean {
    this.taken = false;
    if (key.key === "Dead") {
      this.dead = true;
      return false;
    }
    if (this.dead && gives(key)) {
      this.dead = false;
      return false;
    }
    return !this.elsewhere(key);
  }

  /** Whether `key` is an input method's, a modifier alone, or the browser's to paste by. */
  private elsewhere(key: Key): boolean {
    return isTaken(key) || key.key === "AltGraph" || (!this.mac && pastes(key));
  }

  /**
   * The terminal sent the key. What was typed before it can be corrected no
   * more, since the cursor may be anywhere.
   */
  took(): void {
    this.taken = true;
    this.empties();
  }

  /**
   * The field is about to change, by a change of `kind` (Input Events,
   * "inputType"). What it holds that was never typed, as a selection that
   * xterm.js put there, is neither sent nor taken back. To delete in an empty
   * field changes nothing, and is the Backspace key all the same.
   */
  begins(kind?: string): void {
    if (this.composing) {
      return;
    }
    const { value, selectionStart, selectionEnd } = this.field;
    if (value !== this.held) {
      this.held = value.slice(0, selectionStart) + value.slice(selectionEnd);
    }
    if (this.held === "" && kind === "deleteContentBackward") {
      this.send(DEL);
    }
  }

  /** The user begins to compose a text, or is done with it. */
  composes(composing: boolean): void {
    this.begins();
    this.composing = composing;
    this.changed();
  }

  /**
   * The field has changed: what is new is sent, unless it is being composed.
   * An on-screen keyboard may compose every word. A character that is awaited
   * as a key is not kept until the word is done, and the rest of the word is
   * sent as it comes.
   */
  changed(): void {
    if (this.composing && !this.awaits()) {
      return;
    }
    const { value } = this.field;
    const text = this.difference(value);
    this.held = value;
    if (text) {
      this.composing = false;
      this.send(text);
      // What takes a key may empty the field.
      this.held = this.field.value;
    }
    if (value.endsWith("\n")) {
      this.empties();
    }
  }

  /** What makes what was sent before into `value`: a DEL for each character that is gone, and the new text. */
  private difference(value: string): string {
    const before = characters(this.held);
    const now = characters(value);
    const differs = before.findIndex((character, at) => character !== now[at]);
    const same = differs < 0 ? before.length : differs;
    const added = now.slice(same).join("").replace(/\r?\n/g, "\r");
    return DEL.repeat(before.length - same) + added;
  }

  private empties(): void {
    this.field.value = "";
    this.held = "";
  }
}

/** Whether an input method took `key`. */
export function isTaken({ isComposing, keyCode }: Pick<Key, "isComposing" | "keyCode">): boolean {
  return isComposing || keyCode === TAKEN;
}

/** Whether `key` is Ctrl+V, by which every browser pastes that is not on a Mac. */
export function pastes({ keyCode, ctrlKey, altKey, metaKey, shiftKey }: Key): boolean {
  return keyCode === V && ctrlKey && !(altKey || metaKey || shiftKey);
}

/** Whether `key` gives a character, and is no command. */
function gives({ key, ctrlKey, altKey, metaKey }: Key): boolean {
  return key.length === 1 && !ctrlKey && !altKey && !metaKey;
}
