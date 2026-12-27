// The key presses that the page makes itself: for a key of the key row, and
// for one that is typed while a modifier of the row is down. Each is what a
// browser tells of the same key on a US keyboard, because xterm.js reads a
// key with a modifier by its place there.
import type { Modifier } from "./modifiers";

/** A key press, as far as the page and xterm.js read it. */
export type Chord = Pick<KeyboardEvent, "key" | "keyCode" | "ctrlKey" | "altKey" | "shiftKey">;
type Raw = Pick<Chord, "key" | "keyCode">;

/** The keys that give no character, by their names in the preference `key_row`. */
const NAMED: Record<string, Raw | undefined> = {
  Esc: { key: "Escape", keyCode: 27 },
  Tab: { key: "Tab", keyCode: 9 },
  Enter: { key: "Enter", keyCode: 13 },
  PageUp: { key: "PageUp", keyCode: 33 },
  PageDown: { key: "PageDown", keyCode: 34 },
  End: { key: "End", keyCode: 35 },
  Home: { key: "Home", keyCode: 36 },
  Left: { key: "ArrowLeft", keyCode: 37 },
  Up: { key: "ArrowUp", keyCode: 38 },
  Right: { key: "ArrowRight", keyCode: 39 },
  Down: { key: "ArrowDown", keyCode: 40 },
  Delete: { key: "Delete", keyCode: 46 },
};

/** The function keys, in the order of their key codes, and the code of the first. */
const FUNCTIONS = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
const F1 = 112;

/** The keys that text stands for. */
const CONTROLS: Record<string, Raw | undefined> = {
  "\x7f": { key: "Backspace", keyCode: 8 },
  "\r": { key: "Enter", keyCode: 13 },
  "\n": { key: "Enter", keyCode: 13 },
};

/** The two characters of each key that is no letter, without Shift and with it, by the key's code. */
const PLACES: Record<number, string> = {
  32: " ",
  48: "0)",
  49: "1!",
  50: "2@",
  51: "3#",
  52: "4$",
  53: "5%",
  54: "6^",
  55: "7&",
  56: "8*",
  57: "9(",
  186: ";:",
  187: "=+",
  188: ",<",
  189: "-_",
  190: ".>",
  191: "/?",
  192: "`~",
  219: "[{",
  220: "\\|",
  221: "]}",
  222: "'\"",
};

/** The key that gives the byte of `Ctrl` and this character, where that is not the character's own. */
const CONTROLLED: Record<string, number | undefined> = { "@": 32, _: 55 };

/** The letters, in the order of their key codes, and the code of the first. */
const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const A = 65;

/** The key code of `character`, and whether its key gives it with Shift. A character that is not on the keyboard has none. */
function place(character: string): { keyCode: number; shifted: boolean } {
  const letter = LETTERS.indexOf(character.toUpperCase());
  if (letter >= 0) {
    return { keyCode: A + letter, shifted: LETTERS.includes(character) };
  }
  const found = Object.entries(PLACES).find(([, both]) => both.includes(character));
  return { keyCode: Number(found?.[0] ?? 0), shifted: found?.[1].at(1) === character };
}

/** The press of `raw` with `held`, and with Shift if `shifted`. */
function chord({ key, keyCode }: Raw, held: readonly string[], shifted = false): Chord {
  const [ctrlKey, altKey] = [held.includes("Ctrl"), held.includes("Alt")];
  return { key, keyCode, ctrlKey, altKey, shiftKey: shifted || held.includes("Shift") };
}

/**
 * The press of the key of `character` with `held`. With Ctrl the character
 * is that key whatever its case: an on-screen keyboard may begin with a
 * capital by itself.
 */
function character(character: string, held: readonly string[]): Chord {
  const { keyCode, shifted } = place(character);
  if (held.includes("Ctrl")) {
    return chord({ key: character.toLowerCase(), keyCode: CONTROLLED[character] ?? keyCode }, held);
  }
  const key = held.includes("Shift") ? character.toUpperCase() : character;
  return chord({ key, keyCode }, held, shifted);
}

/** The press of the key that `key_row` calls `name`, with `held`. */
export function pressed(name: string, held: readonly Modifier[]): Chord {
  const at = FUNCTIONS.indexOf(name);
  const raw = at >= 0 ? { key: name, keyCode: F1 + at } : NAMED[name];
  return raw ? chord(raw, held) : character(name, held);
}

/** The press of the prefix, which the monitor library calls `name`. */
export function prefixed(name: string): Chord {
  const held = name.split("+");
  const key = held.pop() as string;
  return character(key === "Space" ? " " : key, held);
}

/** `press`, which gives no character, with `held` too. */
export function joined({ key, keyCode, shiftKey }: Omit<Chord, "ctrlKey" | "altKey">, held: readonly Modifier[]): Chord {
  return chord({ key, keyCode }, held, shiftKey);
}

/**
 * What `text` is with `held`: the press of its key, or the text to type
 * where Shift alone is held, which makes it a capital. More than one
 * character, as a word that was swiped, is no key, and is typed as it is.
 */
export function written(text: string, held: readonly Modifier[]): Chord | string {
  if ([...text].length !== 1) {
    return text;
  }
  const control = CONTROLS[text];
  if (control) {
    return chord(control, held);
  }
  return held.join() === "Shift" ? text.toUpperCase() : character(text, held);
}
