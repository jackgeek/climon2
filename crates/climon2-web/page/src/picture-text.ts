// The text of Snapshot mode's picture (#1986; WTERM-10 of the web monitor
// acceptance documents). The picture (picture.ts) is made of the texts that
// the page showed, in their order. What of them is copied is text that can be
// seen: a text that was cut on the page is cut in the picture too, and a
// character that draws nothing is left out, as in every copy.
//
// Each row of the session is one line. What else stands beside something on
// the page is on its line, with a space between, and what stands below it is
// on the next.

/** A place on the page, in CSS pixels. */
export type Box = Pick<DOMRect, "left" | "top" | "right" | "bottom">;

/** A text of the picture, or the part of one that is selected. */
export type Piece = {
  text: string;
  /** The number of its line. */
  line: number;
  /** Whether it is of a row of the session, whose texts stand together. */
  cells: boolean;
};

/** What is seen of a cut text at its end. */
const CUT = "…";
/** How much of a character, in CSS pixels, may be out of sight at an edge: places are no whole numbers. */
const SLACK = 1;

/** The part of `box` that is in `room`. Its sides cross where there is none. */
export function within(box: Box, room: Box): Box {
  return {
    left: Math.max(box.left, room.left),
    top: Math.max(box.top, room.top),
    right: Math.min(box.right, room.right),
    bottom: Math.min(box.bottom, room.bottom),
  };
}

/** Whether nothing of `box` is in `room`. */
export function outside(box: Box, room: Box): boolean {
  const { left, top, right, bottom } = within(box, room);
  return right <= left || bottom <= top;
}

/** Whether all of `box` is in `room`. */
export function inside(box: Box, room: Box): boolean {
  return box.left >= room.left - SLACK && box.top >= room.top - SLACK && box.right <= room.right + SLACK && box.bottom <= room.bottom + SLACK;
}

/** Whether a character at `box` is seen in `room`: across all of it, and down any of it, as a row that is scrolled halfway is. */
function seen(box: Box, room: Box): boolean {
  return box.left >= room.left - SLACK && box.right <= room.right + SLACK && !outside(box, room);
}

/**
 * What of a text is seen in `room`, by its `characters` and where each is. A
 * text that is `dotted` ends in dots where it is cut, in place of its last
 * character that would be seen.
 */
export function shown(characters: readonly { text: string; box: Box }[], room: Box, dotted: boolean): string {
  const left = characters.filter(({ box }) => seen(box, room)).map(({ text }) => text);
  const cut = dotted && left.length > 0 && left.length < characters.length;
  return cut ? left.slice(0, -1).join("") + CUT : left.join("");
}

/** Whether what is at `after` stands on the line of what is at `before`, at its right. */
export function beside(before: Box, after: Box): boolean {
  const middle = (after.top + after.bottom) / 2;
  return after.left >= before.right - SLACK && middle > before.top && middle < before.bottom;
}

/** `text` as it is copied: with plain spaces, and without what draws nothing. */
export function plain(text: string): string {
  return text.replace(/\u00a0/g, " ").replace(/(?!\n)[\p{Cc}\p{Default_Ignorable_Code_Point}]/gu, "");
}

/** The text of `pieces`, in their order. Empty when nothing of it can be seen. */
export function joined(pieces: readonly Piece[]): string {
  const lines: string[] = [];
  let last: number | undefined;
  for (const { text, line, cells } of pieces) {
    if (line === last) {
      lines.push(`${lines.pop()}${cells ? "" : " "}${plain(text)}`);
    } else {
      lines.push(plain(text));
    }
    last = line;
  }
  const text = lines.map((line) => line.trimEnd()).join("\n");
  return text.trim() && text;
}
