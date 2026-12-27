// The height of the annotations drawer (resolution #1138, items 10 and 11;
// WANN-03 of the web monitor acceptance documents). It is a web view
// preference, which every web view shares. Whether the drawer is open is not.
import type { Choices } from "./choices";

/** The least height of the drawer, in CSS pixels, as all here are: room for its heading, the name and the colour, and beside them three lines of the note and what is said under it. */
export const LEAST = 180;

/** The greatest height of the drawer in a column `room` high. */
export function most(room: number): number {
  return Math.max(LEAST, Math.floor(room / 2));
}

/** The height of a drawer that is to be `height` high, in a column `room` high: at most half of it, but always the least. */
function fitted(height: number, room: number): number {
  return Math.max(LEAST, Math.min(Math.round(height), most(room)));
}

export class DrawerHeight {
  /** The height to which the user has dragged the drawer, until they let go. */
  private dragged: number | undefined;

  constructor(private readonly choices: Choices) {}

  /** The height of the drawer in a column `room` high. */
  in(room: number): number {
    return fitted(this.dragged ?? this.choices.now.annotations_height, room);
  }

  /** The user drags the drawer's top edge, and it would be `height` high now. */
  drag(height: number, room: number): void {
    this.dragged = fitted(height, room);
  }

  /** The user let go of the edge, so the height is chosen. */
  drop(): void {
    this.choices.choose("annotations_height", this.dragged ?? this.choices.now.annotations_height);
    this.dragged = undefined;
  }

  /** The drag was taken from the user, and chose nothing. */
  cancel(): void {
    this.dragged = undefined;
  }

  /** Makes the drawer `by` pixels higher, as it is in a column `room` high. */
  grow(by: number, room: number): void {
    this.choices.choose("annotations_height", fitted(this.in(room) + by, room));
  }
}
