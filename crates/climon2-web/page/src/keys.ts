// What the monitor library calls the key of a press, and what a terminal
// sends for a key by that name (docs/tui/keyboard.md, "Binding vocabulary").
// The library's key table and its routing know a key by its name alone.
import { MODIFIERS } from "./loss";
import { type Key, isTaken } from "./typing";

/** A key press, as the browser describes it. */
export type Press = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey">;

/** The library's names of the keys that have one of their own. */
const NAMED: Record<string, string | undefined> = {
  Tab: "Tab",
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

/** The number of each modifier that a named key takes. */
const MODIFIED: Record<string, number | undefined> = { Alt: 3, Ctrl: 5 };

/** What a terminal sends for the other keys, by their names in the browser. */
const PLAIN: Record<string, string | undefined> = { Enter: "\r", Escape: "\x1b", Backspace: "\x7f", " ": " " };

/**
 * The keys that edit text in a text field of a browser, by their names here:
 * on a Mac those that it has in every text field, and elsewhere select all,
 * copy, paste, cut, redo, undo, and those that move or delete by a word or go
 * to an end. A Mac has the first six on its command key, which is no
 * command's here.
 */
const EDITING: Record<"mac" | "other", ReadonlySet<string | undefined>> = {
  mac: new Set("Ctrl+A Ctrl+B Ctrl+D Ctrl+E Ctrl+F Ctrl+H Ctrl+K Ctrl+T Ctrl+Y Alt+Left Alt+Right Alt+Delete".split(" ")),
  other: new Set(
    "Ctrl+A Ctrl+C Ctrl+V Ctrl+X Ctrl+Y Ctrl+Z Ctrl+Shift+Z Ctrl+Left Ctrl+Right Ctrl+Home Ctrl+End Ctrl+Delete".split(" "),
  ),
};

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

/**
 * What browsers call the Pause key with `Ctrl`, which is Ctrl+Break: by the
 * system it is another key than Pause alone (Windows: `Cancel`; X11: Break,
 * which Chromium calls `Attn`).
 */
const BREAK = ["Cancel", "Pause", "Attn"];

/** Whether `press` is Ctrl+Break, whatever else is held. */
export function breaks(press: Key): boolean {
  return press.ctrlKey && counts(press) && BREAK.includes(press.key);
}

/** Whether the key that the library calls `name` edits text in a text field, on a `mac` or elsewhere. */
export function edits(name: string | undefined, mac: boolean): boolean {
  return EDITING[mac ? "mac" : "other"].has(name);
}

/** The name of the character `character`, typed without `Ctrl` and `Alt`. A capital is `Shift` and its letter. */
export function character(character: string): string | undefined {
  if (LETTER.test(character)) {
    const capital = character.toUpperCase();
    return character === capital ? `Shift+${capital}` : capital;
  }
  return /^[^\s\p{C}]$/u.test(character) ? character : undefined;
}

/** The letter on the key of `press`: that of its place where the layout has no Latin one. */
function letter({ key, keyCode }: Key): string | undefined {
  if (LETTER.test(key)) {
    return key.toUpperCase();
  }
  const place = String.fromCharCode(keyCode);
  return key > "~" && /[A-Z]/.test(place) ? place : undefined;
}

/** The modifiers of `press`, in the library's order. */
function modifiers({ ctrlKey, altKey, shiftKey }: Key): string[] {
  const held: [boolean, string][] = [
    [ctrlKey, "Ctrl"],
    [altKey, "Alt"],
    [shiftKey, "Shift"],
  ];
  return held.filter(([down]) => down).map(([, name]) => name);
}

/** The name of `Ctrl` and the key of `press`, which has no letter. */
function control({ key, keyCode, shiftKey }: Key): string | undefined {
  const other = CONTROL[key] ?? (shiftKey ? undefined : PLACES[keyCode]);
  return other && `Ctrl+${other}`;
}

/** The name of the key of `press`, which has a character and is held with `Ctrl` or `Alt`. */
function held(press: Key): string | undefined {
  const own = letter(press);
  if (own) {
    return [...modifiers(press), own].join("+");
  }
  return press.ctrlKey ? control(press) : undefined;
}

/** The name of the key of `press`, which has a name of its own. It takes one modifier at most, and `Tab` takes others than the rest. */
function own(press: Key): string | undefined {
  const name = NAMED[press.key];
  const held = modifiers(press).join();
  const taken = name === "Tab" ? ["", "Shift"] : ["", "Ctrl", "Alt"];
  if (!name || !taken.includes(held)) {
    return undefined;
  }
  return held ? `${held}+${name}` : name;
}

/** Whether the modifiers of `press` choose its character: AltGr, or Option on a `mac`. */
function composes({ ctrlKey, altKey }: Key, mac: boolean): boolean {
  return altKey && (ctrlKey || mac);
}

/** The name of the key of `press`, which has a character. */
function printed(press: Key, mac: boolean): string | undefined {
  const { key, ctrlKey, altKey } = press;
  if (composes(press, mac)) {
    return LETTER.test(key) ? undefined : character(key);
  }
  return ctrlKey || altKey ? held(press) : character(key);
}

/**
 * The library's name for the key of `press`, or none where it has none, as
 * for Enter and Escape. On a `mac`, Option gives another character and is no
 * modifier of it, as AltGr is none elsewhere, which some browsers tell as
 * `Ctrl` and `Alt` together.
 */
export function named(press: Key, mac: boolean): string | undefined {
  return [...press.key].length > 1 ? own(press) : printed(press, mac);
}

/**
 * What the key of `press` is called where one that the library has no name
 * for is to be called something too: its modifiers and the browser's name,
 * as in `Ctrl+Shift+Home`. The library then says why it is no command's.
 */
export function spoken(press: Press & Key, mac: boolean): string {
  const { key } = press;
  const raw = LETTER.test(key) ? key.toUpperCase() : (NAMED[key] ?? key);
  return named(press, mac) ?? [...modifiers(press), raw === " " ? "Space" : raw].join("+");
}

/**
 * What a terminal sends for the key of `press`, named `name`, where no
 * terminal reads the key itself. Nothing for a key that has no bytes of its
 * own, such as `Ctrl+Shift+T`.
 */
export function sent({ key: raw }: Pick<Press, "key">, name: string | undefined): string {
  return name === undefined ? (PLAIN[raw] ?? "") : bytes(name);
}

/** What a terminal sends for the key that the library calls `name`. */
export function bytes(name: string): string {
  if (name.length < 2) {
    return name.toLowerCase();
  }
  const held = name.split("+");
  const key = held.pop() as string;
  return key.length === 1 || key === "Space" ? written(held, key) : sequence(held, key);
}

/** What a terminal sends for the character `key` with the modifiers `held`. */
function written(held: string[], key: string): string {
  if (held.includes("Ctrl")) {
    return held.length > 1 ? "" : controlled(key);
  }
  const cased = held.includes("Shift") ? key : key.toLowerCase();
  return held.includes("Alt") ? `\x1b${cased}` : cased;
}

/** The byte of `Ctrl` and the character `key`. */
function controlled(key: string): string {
  return LETTER.test(key) ? String.fromCharCode(key.charCodeAt(0) & 0x1f) : (BYTES[key] ?? "");
}

/** What a terminal sends for the named key `key` with the modifiers `held`, of which there is one at most. */
function sequence([held]: string[], key: string): string {
  if (key === "Tab") {
    return held ? "\x1b[Z" : "\t";
  }
  const [number, last] = SEQUENCES[key] as [number, string];
  return held ? `\x1b[${number};${MODIFIED[held]}${last}` : `\x1b[${last === "~" ? number : ""}${last}`;
}
