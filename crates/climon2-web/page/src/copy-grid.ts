// Draws the cells of a snapshot in the copy panel, where the user marks a
// rectangle of them (marks.ts). Only the rows in sight are in the document,
// for a snapshot can have many thousands. Every character is drawn on as
// many cells as it has, whatever the width of its picture.
import { Marks } from "./marks";
import { type Cell, boxed, cells } from "./plain-text";
import { sink } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The height of a row, in pixels: that of `#copy-rows` in panels.css. */
const HIGH = 20;

/** How close to an edge the mouse scrolls as it marks, in pixels. */
const EDGE = 12;

/** The characters that the page's font draws on one cell for sure. */
const NARROW = /^[ -~]$/;

/** A row of the document that draws `text`. */
function drawn(text: string): HTMLElement {
  // The cells of a session's text: text nodes, and an element for each that is wide.
  const row = sink(document.createElement("div"), "copy-cell");
  const all = cells(text);
  for (const [at, one] of all.entries()) {
    if (NARROW.test(one)) {
      row.append(one);
    } else if (one !== "") {
      const cell = document.createElement("span");
      cell.textContent = one;
      cell.className = all[at + 1] === "" ? "wide" : "";
      row.append(cell);
    }
  }
  return row;
}

export class CopyGrid {
  readonly marks = new Marks();
  private readonly grid = element("copy-grid");
  private rows: readonly string[] = [];
  private columns = 0;
  /** The first row that is drawn, and how many are. */
  private seen = "";
  /** Whether the pointer that was pressed last is a finger. */
  private finger = false;

  /** `changed` is called when something else is marked. */
  constructor(
    private readonly changed: () => void,
    signal: AbortSignal,
  ) {
    const { grid, marks } = this;
    const hears = <Name extends keyof HTMLElementEventMap>(
      name: Name,
      hear: (event: HTMLElementEventMap[Name]) => void,
    ) => grid.addEventListener(name, hear as EventListener, { signal });
    hears("scroll", () => this.draws());
    hears("pointerdown", (event) => {
      this.finger = event.pointerType === "touch";
      if (!this.finger && event.button === 0 && this.over(event)) {
        grid.setPointerCapture(event.pointerId);
        marks.starts(this.cell(event));
        this.marked();
      }
    });
    hears("pointermove", (event) => {
      if (grid.hasPointerCapture(event.pointerId) && !this.finger) {
        marks.reaches(this.cell(event));
        this.follows(event);
        this.marked();
      }
    });
    hears("click", (event) => {
      if (this.finger && this.over(event)) {
        marks.taps(this.cell(event));
        this.marked();
      }
    });
    hears("keydown", (event) => {
      const { key, shiftKey, ctrlKey, altKey, metaKey } = event;
      const page = Math.floor(grid.clientHeight / HIGH);
      const room = { rows: this.rows.length, columns: this.columns, page };
      if (![ctrlKey, altKey, metaKey].some(Boolean) && room.rows > 0 && marks.moves(key, shiftKey, room)) {
        event.preventDefault();
        this.sees(marks.at as Cell);
        this.marked();
      }
    });
    window.addEventListener("resize", () => this.draws(), { signal });
  }

  /** What is marked, as it is copied. Nothing when nothing is. */
  get text(): string {
    const { box } = this.marks;
    return box ? boxed(this.rows, box) : "";
  }

  /** Holds `rows` from now on, in place of others with the same cells. */
  turns(rows: readonly string[]): void {
    this.rows = rows;
    this.seen = "";
    this.draws();
  }

  /** Holds `rows` from now on, with nothing marked, and is at their end. */
  holds(rows: readonly string[]): void {
    this.rows = rows;
    this.columns = rows.reduce((most, text) => Math.max(most, cells(text).length), 1);
    this.marks.clears();
    this.seen = "";
    element("copy-cells").style.height = `${rows.length * HIGH}px`;
    element("copy-cells").style.width = `${this.columns}ch`;
    this.grid.scrollTo(0, this.grid.scrollHeight);
    this.draws();
    this.marked();
  }

  /** Whether `event` is over the cells, and not over a scroll bar. */
  private over({ clientX, clientY }: MouseEvent): boolean {
    const { left, top } = this.grid.getBoundingClientRect();
    const { clientLeft, clientTop, clientWidth, clientHeight } = this.grid;
    const [x, y] = [clientX - left - clientLeft, clientY - top - clientTop];
    return this.rows.length > 0 && x < clientWidth && y < clientHeight;
  }

  /** The width of a cell, in pixels. */
  private get wide(): number {
    return element("copy-cells").getBoundingClientRect().width / this.columns;
  }

  /** The cell under `event`, or the nearest to it. */
  private cell({ clientX, clientY }: MouseEvent): Cell {
    const { left, top } = element("copy-cells").getBoundingClientRect();
    const nearest = (at: number, count: number) => Math.max(0, Math.min(Math.floor(at), count - 1));
    return {
      row: nearest((clientY - top) / HIGH, this.rows.length),
      column: nearest((clientX - left) / this.wide, this.columns),
    };
  }

  /** Scrolls as the mouse marks at an edge. */
  private follows({ clientX, clientY }: MouseEvent): void {
    const { left, right, top, bottom } = this.grid.getBoundingClientRect();
    const towards = (at: number, from: number, to: number) => Number(at > to - EDGE) - Number(at < from + EDGE);
    this.grid.scrollBy(towards(clientX, left, right) * this.wide, towards(clientY, top, bottom) * HIGH);
  }

  /** Has all of `cell` in sight. */
  private sees({ row, column }: Cell): void {
    const { grid, wide } = this;
    const near = (at: number, size: number, from: number, room: number) =>
      Math.min(at, Math.max(from, at + size - room));
    grid.scrollTo(
      near(column * wide, wide, grid.scrollLeft, grid.clientWidth - 2 * EDGE),
      near(row * HIGH, HIGH, grid.scrollTop, grid.clientHeight - 2 * EDGE),
    );
  }

  /** Draws the rows that are in sight. */
  private draws(): void {
    const first = Math.max(0, Math.floor(this.grid.scrollTop / HIGH) - 1);
    const last = first + Math.ceil(this.grid.clientHeight / HIGH) + 2;
    if (this.seen !== `${first} ${last}`) {
      this.seen = `${first} ${last}`;
      element("copy-rows").style.top = `${first * HIGH}px`;
      element("copy-rows").replaceChildren(...this.rows.slice(first, last).map(drawn));
    }
  }

  /** Draws what is marked. */
  private marked(): void {
    const { box } = this.marks;
    const mark = element("copy-mark");
    mark.hidden = !box;
    if (box) {
      const { top, bottom, left, right } = box;
      mark.style.top = `${top * HIGH}px`;
      mark.style.height = `${(bottom - top + 1) * HIGH}px`;
      mark.style.left = `${left}ch`;
      mark.style.width = `${right - left + 1}ch`;
    }
    this.changed();
  }
}
