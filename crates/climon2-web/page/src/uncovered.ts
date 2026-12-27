// What the on-screen keyboard leaves of the page. Most browsers lay a page
// out as if the keyboard were not there, and say in their visual viewport
// how much of it is seen. A page that is zoomed in is seen in part as well,
// and that part says nothing of a keyboard until the zoom is taken out.

/** What a browser says of its visual viewport (CSSOM View, `VisualViewport`). */
export type Viewport = Pick<VisualViewport, "height" | "scale" | "offsetTop">;

/** The part of the page above the keyboard: its height, and how far down the page it starts. */
export type Uncovered = { height: number; top: number };

/** What is lost of a page to rounding and no keyboard, at most. */
const ROUNDING = 8;

/** What a keyboard leaves of a page that is `whole` high, or nothing where there is none. */
export function uncovered(
  { height, scale, offsetTop }: Viewport,
  whole: number,
): Uncovered | undefined {
  const seen = height * scale;
  if (seen >= whole - ROUNDING) {
    return undefined;
  }
  // A user who is zoomed in moves about in the page, which stays.
  return { height: seen, top: scale > 1 ? 0 : offsetTop };
}

/**
 * Whether the status strip gives its room to the key row: a keyboard leaves
 * `above`, and that is less than the two need, which are `strip` and `keys`
 * high. One that does not show is 0 high, and then the other has the room.
 */
export function yields(above: Uncovered | null | undefined, strip: number, keys: number): boolean {
  return !!above && strip > 0 && keys > 0 && above.height < strip + keys;
}
