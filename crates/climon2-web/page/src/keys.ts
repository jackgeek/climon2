// What the monitor library calls the key of a press, and what a terminal
// sends for a key by that name (docs/tui/keyboard.md, "Binding vocabulary").
// The library's key table and its routing know a key by its name alone.
import { MODIFIERS } from "./loss";
import { type Key, isTaken } from "./typing";

/** A key press, as the browser describes it. */
export type Press = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey">;

/** The library's names of the keys that have one of their own. `Tab` is apart: it takes other modifiers. */
const NAMED: Record<string, string | undefined> = {
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Home: "Home",
  End: "End",
  Delete: "Delete",
};

/**
 * What `Ctrl` and a key that is no letter are called, by the character of
 * the key. Two of them send one byte, and the library has one name for both.
 */
const CONTROL: Record<string, string | undefined> = {
  " ": "Space",
  "@": "Space",
  "]": "5",
  "5": "5",
  "^": "6",
  "6": "6",
  _: "7",
  "7": "7",
  "[": "[",
  "3": "[",
  "\\": "\\",
  "4": "\\",
};

/** The same by the key's place, without `Shift`, where the layout has another character there. xterm.js sends the same byte for it. */
const PLACES: Record<number, string | undefined> = {
  51: "[",
  52: "\\",
  53: "5",
  54: "6",
  55: "7",
  219: "[",
  220: "\\",
  221: "5",
};

/** The byte of `Ctrl` and a key that is no letter, by the key's name. */
const BYTES: Record<string, string | undefined> = {
  Space: "\x00",
  "[": "\x1b",
  "\\": "\x1c",
  "5": "\x1d",
  "6": "\x1e",
  "7": "\x1f",
};

/** What a terminal sends for a named key: the number before its modifiers, and its last character. */
const SEQUENCES: Record<string, [number, string] | undefined> = {
  Up: [1, "A"],
  Down: [1, "B"],
  Right: [1, "C"],
  Left: [1, "D"],
  Home: [1, "H"],
  End: [1, "F"],
  Delete: [3, "~"],
  PageUp: [5, "~"],
  PageDown: [6, "~"],
};

/** What a terminal sends for the other keys, by their names in the browser. */
const PLAIN: Record<string, string | undefined> = { Enter: "\r", Escape: "\x1b", Backspace: "\x7f", " ": " " };

const LETTER = /^[a-z]$/i;

/**
 * Whether `press` is a key that anybody has for a command: not a modifier
 * alone, nor the browser's or the system's, with the command key, nor one
 * that only begins a character or that an input method took. What those
 * give comes as text.
 */
export function counts(press: Key): boolean {
  return !(press.metaKey || isTaken(press) || press.key === "Dead" || MODIFIERS.includes(press.key));
}

/** The name of the character `character`, typed without `Ctrl` and `Alt`. A capital is `Shift` and its letter. */
export function character(character: string): string | undefined {
  if (LETTER.test(character)) {
    const capital = character.toUpperCase();
    return character === capital ? `Shift+${capital}` : capital;
  }
  return [...character].length === 1 && /^[^\s\p{C}]$/u.test(character) ? character : undefined;
}

/** The letter on the key of `press`: that of its place where the layout has no Latin one. */
function letter({ key, keyCode }: Key): string | undefined {
  if (LETTER.test(key)) {
    return key.toUpperCase();
  }
  const place = String.fromCharCode(keyCode);
  return key.length === 1 && key > "\x7f" && /^[A-Z]$/.test(place) ? place : undefined;
}

/** The name of the key of `press`, which has a character and is held with `Ctrl` or `Alt`. */
function held(press: Key): string | undefined {
  const { key, keyCode, ctrlKey, shiftKey } = press;
  const own = letter(press);
  const modifier = ctrlKey ? "Ctrl" : "Alt";
  if (own) {
    return `${modifier}+${shiftKey ? "Shift+" : ""}${own}`;
  }
  const other = ctrlKey ? (CONTROL[key] ?? (shiftKey ? undefined : PLACES[keyCode])) : undefined;
  return other && `Ctrl+${other}`;
}

/** The name of the key of `press`, which has a name of its own. */
function own({ key, ctrlKey, altKey, shiftKey }: Key): string | undefined {
  const modifiers = [ctrlKey && "Ctrl", altKey && "Alt", shiftKey && "Shift"].filter(Boolean);
  if (key === "Tab") {
    return ctrlKey || altKey ? undefined : [...modifiers, key].join("+");
  }
  const name = NAMED[key];
  return name && modifiers.length < 2 && !shiftKey ? [...modifiers, name].join("+") : undefined;
}

/**
 * The library's name for the key of `press`, or none where it has none, as
 * for Enter and Escape. On a `mac`, Option gives another character and is no
 * modifier of it, as AltGr is none elsewhere, which some browsers tell as
 * `Ctrl` and `Alt` together.
 */
export function named(press: Key, mac: boolean): string | undefined {
  const { key, ctrlKey, altKey } = press;
  if ([...key].length > 1) {
    return own(press);
  }
  if (altKey && (ctrlKey || mac)) {
    return LETTER.test(key) ? undefined : character(key);
  }
  return ctrlKey || altKey ? held(press) : character(key);
}

/**
 * What a terminal sends for the key of `press`, named `name`, where no
 * terminal reads the key itself. Nothing for a key that has no bytes of its
 * own, such as `Ctrl+Shift+T`.
 */
export function sent({ key: raw }: Pick<Press, "key">, name: string | undefined): string {
  if (name === undefined) {
    return PLAIN[raw] ?? "";
  }
  if (name.length === 1) {
    return name.toLowerCase();
  }
  const held = name.split("+");
  const key = held.pop() as string;
  return key.length === 1 || key === "Space" ? written(held, key) : sequence(held, key);
}

/** What a terminal sends for the character `key` with the modifiers `held`. */
function written(held: string[], key: string): string {
  const cased = held.includes("Shift") ? key : key.toLowerCase();
  if (!held.includes("Ctrl")) {
    return held.includes("Alt") ? `\x1b${cased}` : cased;
  }
  if (held.length > 1) {
    return "";
  }
  return LETTER.test(key) ? String.fromCharCode(key.charCodeAt(0) & 0x1f) : (BYTES[key] ?? "");
}

/** What a terminal sends for the named key `key` with the modifiers `held`, of which there is one at most. */
function sequence([held]: string[], key: string): string {
  if (key === "Tab") {
    return held ? "\x1b[Z" : "\t";
  }
  const [number, last] = SEQUENCES[key] as [number, string];
  if (!held) {
    return last === "~" ? `\x1b[${number}~` : `\x1b[${last}`;
  }
  return `\x1b[${number};${held === "Alt" ? 3 : 5}${last}`;
}
