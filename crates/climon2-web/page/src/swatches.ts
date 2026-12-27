// The choices of the colour picker, what each is called, and which one an
// arrow key goes to (resolution #1139, item 35; WANN-07 of the web monitor
// acceptance documents): the same as in a TUI monitor's picker.

/** A session's colour, by its token. Null is none. */
export type Colour = string | null;

const PLAIN = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
const BRIGHT = "bright-";

/** The two rows of the picker: none and the eight colours, and the bright form of each, which has its place under it. */
export const ROWS: readonly (readonly Colour[])[] = [[null, ...PLAIN], PLAIN.map((colour) => BRIGHT + colour)];

/** What `colour` is called. */
export function named(colour: Colour): string {
  return colour?.replace("-", " ") ?? "none";
}

/** The choice `by` places on from `colour` in its row, whose ends meet. */
const along = (by: 1 | -1) => (colour: Colour) => {
  const [row] = ROWS.filter((row) => row.includes(colour));
  return row[(row.indexOf(colour) + by + row.length) % row.length];
};

/** The bright form of a colour, or the colour of a bright form. None has no other form. */
function across(colour: Colour): Colour {
  if (colour === null) {
    return null;
  }
  return colour.startsWith(BRIGHT) ? colour.slice(BRIGHT.length) : BRIGHT + colour;
}

/** The choice that each arrow key goes to from another one. */
export const ARROWS: Readonly<Record<string, (from: Colour) => Colour>> = {
  ArrowLeft: along(-1),
  ArrowRight: along(1),
  ArrowUp: across,
  ArrowDown: across,
};
