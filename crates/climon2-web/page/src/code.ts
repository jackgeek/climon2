// The boxes of the pairing page that take the pairing code, one for each
// of its characters. A code is typed in any case, with a space or a hyphen
// between its groups or with none, or pasted whole: what a code cannot hold
// fills no box. Whether a code is the right one is for the web monitor.

/** How many characters a pairing code has. */
const LENGTH = 8;

/** The boxes with nothing in them. */
export const EMPTY: readonly string[] = Array.from({ length: LENGTH }, () => "");

/** The boxes, and the one to type in next. */
export type Entry = { boxes: string[]; focus: number };

/**
 * The boxes once box `at` of `boxes` holds `text`: nothing, a character
 * that was typed, or a text that was pasted.
 */
export function typed(boxes: readonly string[], at: number, text: string): Entry {
  const characters = text.toUpperCase().match(/[0-9A-Z]/g) ?? [""];
  const filled = [...boxes.slice(0, at), ...characters, ...boxes.slice(at + characters.length)];
  const focus = at + characters.join("").length;
  return { boxes: filled.slice(0, LENGTH), focus: Math.min(focus, LENGTH - 1) };
}

/** The boxes once the user erased in box `at` of `boxes`, which was empty. */
export function erased(boxes: readonly string[], at: number): Entry {
  const focus = Math.max(at - 1, 0);
  return { boxes: boxes.map((box, index) => (index === focus ? "" : box)), focus };
}

/** The code that `boxes` hold, when every box is filled. */
export function whole(boxes: readonly string[]): string | null {
  return boxes.every((box) => box !== "") ? boxes.join("") : null;
}
