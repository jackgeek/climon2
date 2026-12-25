// The rectangle of cells that the user marks in the copy panel (resolution
// #1139, item LK37, and #1137, AC15): a mouse drags it from corner to
// corner, a finger taps two opposite corners, so that drawing the finger
// still scrolls, and the arrow keys move a cell, from which Shift marks.
import type { Box, Cell } from "./plain-text";

/** How many rows and columns there are, and how many rows are in sight. */
export type Room = { rows: number; columns: number; page: number };

/** How far each key goes. */
const STEPS = new Map<string, (room: Room) => Cell>([
  ["ArrowUp", () => ({ row: -1, column: 0 })],
  ["ArrowDown", () => ({ row: 1, column: 0 })],
  ["ArrowLeft", () => ({ row: 0, column: -1 })],
  ["ArrowRight", () => ({ row: 0, column: 1 })],
  ["PageUp", ({ page }) => ({ row: -page, column: 0 })],
  ["PageDown", ({ page }) => ({ row: page, column: 0 })],
  ["Home", ({ columns }) => ({ row: 0, column: -columns })],
  ["End", ({ columns }) => ({ row: 0, column: columns })],
]);

/** `at` within the first `count`. */
const within = (at: number, count: number) => Math.max(0, Math.min(at, count - 1));

/** How many there are of what is called `name`. */
const counted = (count: number, name: string) => `${count} ${name}${count === 1 ? "" : "s"}`;

export class Marks {
  /** The first corner and the opposite one. */
  private corners: { from: Cell; to: Cell } | undefined;
  /** Whether the user tapped the first corner alone. */
  private half = false;

  /** The cell that the keyboard is at, and that a drag reached. */
  get at(): Cell | undefined {
    return this.corners?.to;
  }

  /** What is marked. */
  get box(): Box | undefined {
    if (!this.corners) {
      return undefined;
    }
    const { from, to } = this.corners;
    return {
      top: Math.min(from.row, to.row),
      bottom: Math.max(from.row, to.row),
      left: Math.min(from.column, to.column),
      right: Math.max(from.column, to.column),
    };
  }

  /** The mouse was pressed on `cell`. */
  starts(cell: Cell): void {
    this.corners = { from: cell, to: cell };
    this.half = false;
  }

  /** The mouse was drawn to `cell`. */
  reaches(cell: Cell): void {
    this.corners = { from: this.corners?.from ?? cell, to: cell };
  }

  /** A finger tapped `cell`. */
  taps(cell: Cell): void {
    if (this.half) {
      this.reaches(cell);
      this.half = false;
    } else {
      this.starts(cell);
      this.half = true;
    }
  }

  /** `key` was pressed, with Shift if it `marks`. The first press comes to the last row. Whether it is a key that moves. */
  moves(key: string, marks: boolean, room: Room): boolean {
    const step = STEPS.get(key)?.(room);
    if (step) {
      const at = this.at ?? { row: room.rows, column: 0 };
      const to = {
        row: within(at.row + step.row, room.rows),
        column: within(at.column + step.column, room.columns),
      };
      if (marks) {
        this.reaches(to);
      } else {
        this.starts(to);
      }
      this.half = false;
    }
    return step !== undefined;
  }

  /** Nothing is marked any more. */
  clears(): void {
    this.corners = undefined;
    this.half = false;
  }

  /** What the panel says of what is marked, or of how to mark on a device that is used by `touch` or not. */
  says(touch: boolean): string {
    const { box } = this;
    if (!box) {
      return touch ? "Tap two opposite corners" : "Drag from corner to corner";
    }
    const rows = counted(box.bottom - box.top + 1, "row");
    const columns = counted(box.right - box.left + 1, "column");
    return this.half ? "Tap the opposite corner" : `${rows} × ${columns}`;
  }
}
