// Where a toast goes (resolutions #1137 and #241; WTOAST-02): to the top
// right of its room, which on a phone is the page's whole width, and from
// there to the nearest place where it covers nothing that must stay in
// sight. What that is, toast-box.ts finds on the page.

/** A rectangle on the page, in CSS pixels. */
export type Box = { left: number; top: number; width: number; height: number };

/** How far a toast stays from the edges of its room and from what it gave way to. */
export const GAP = 8;

/** Whether `one` and `other` have any of the page in common. */
function meet(one: Box, other: Box): boolean {
  const apart = [
    one.left + one.width <= other.left,
    other.left + other.width <= one.left,
    one.top + one.height <= other.top,
    other.top + other.height <= one.top,
  ];
  return !apart.includes(true);
}

/** Whether `one` lies in `room` with a gap all round. */
function within(one: Box, room: Box): boolean {
  const beyond = [
    one.left < room.left + GAP,
    one.top < room.top + GAP,
    one.left + one.width > room.left + room.width - GAP,
    one.top + one.height > room.top + room.height - GAP,
  ];
  return !beyond.includes(true);
}

/**
 * The place in `room` for a toast as large as `size` that covers none of
 * `taken`: the highest one, and of those the one furthest to the right.
 * Undefined when there is none.
 */
export function spot(
  room: Box,
  size: Pick<Box, "width" | "height">,
  taken: readonly Box[],
): Pick<Box, "left" | "top"> | undefined {
  const tops = [room.top, ...taken.map(({ top, height }) => top + height)].map((edge) => edge + GAP);
  const lefts = [room.left + room.width, ...taken.map(({ left }) => left)].map(
    (edge) => edge - GAP - size.width,
  );
  return tops
    .flatMap((top) => lefts.map((left) => ({ left, top })))
    .sort((one, other) => one.top - other.top || other.left - one.left)
    .find((at) => {
      const placed = { ...at, ...size };
      return within(placed, room) && !taken.some((box) => meet(placed, box));
    });
}
