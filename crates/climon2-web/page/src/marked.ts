// The text that is selected in the session's terminal, for the command Copy
// selection (#1986; docs/for-humans/threat-model.md, "Copies of selected text
// from a web view"). xterm.js keeps a selection as a place and not as text:
// what the program writes there afterwards would be copied, though the user
// never selected it. So the text is remembered as it was selected, and a
// selection whose text is another by now is ended.
//
// What is copied is what is shown: a cell that the program concealed is a
// space, and a character that draws nothing is left out.
import type { IBufferCell, IBufferLine, IBufferRange, Terminal } from "@xterm/xterm";
import { plain } from "./picture-text";

/** What it asks of the terminal. */
export type Selectable = Pick<Terminal, "getSelection" | "getSelectionPosition" | "clearSelection" | "onSelectionChange" | "onRender"> & {
  readonly buffer: { readonly active: { getLine(row: number): IBufferLine | undefined } };
};

/** A part of a row: the row, and the columns from its first to the one after its last. */
type Span = { line: IBufferLine; from: number; to: number };

/** Writes a part of a row as text. */
type Writes = (span: Span) => string;

const raw: Writes = ({ line, from, to }) => line.translateToString(true, from, to);

/** What `cell` shows. The second half of a wide character has no width of its own, and is nothing. */
function drawn(cell: IBufferCell): string {
  return cell.isInvisible() || cell.getChars() === "" ? " ".repeat(cell.getWidth()) : cell.getChars();
}

/** As it shows, up to the last cell that was written: a wide character that wrapped leaves one that was not. */
const seen: Writes = ({ line, from, to }) => {
  let [text, kept] = ["", ""];
  for (let column = from; column < to; column += 1) {
    const cell = line.getCell(column) as IBufferCell;
    text += drawn(cell);
    if (cell.getChars() !== "") {
      kept = text;
    }
  }
  return kept;
};

/** The text of `spans`, each written by `writes`. Rows that the terminal wrapped are one line, unless each is `apart`, as in a rectangle. */
function written(spans: readonly Span[], writes: Writes, apart: boolean): string {
  const lines: string[] = [];
  for (const [at, span] of spans.entries()) {
    const before = span.line.isWrapped && !apart && at > 0 ? lines.pop() : "";
    lines.push(before + writes(span));
  }
  return lines.map((line) => line.trimEnd()).join("\n");
}

export class Marked {
  /** The text of the selection when it was made, as the terminal gives it. */
  private held = "";
  /** The shape of its place then. */
  private shape: string | undefined;

  /** `changed` is called when a text comes to be selected, and when none is any more. */
  constructor(
    private readonly terminal: Selectable,
    private readonly changed: () => void,
  ) {
    terminal.onSelectionChange(() => this.looks());
    // While the user drags its end the shape is another, and the text too.
    terminal.onRender(() => this.shape === shape(terminal) && this.checks());
  }

  /** Whether a text is selected that is still what was selected. */
  get any(): boolean {
    this.checks();
    return this.held !== "";
  }

  /** The text that is selected, as it is shown. Empty when none is. */
  get text(): string {
    if (!this.any) {
      return "";
    }
    const { start, end } = this.terminal.getSelectionPosition() as IBufferRange;
    const run = this.spans(start.y, end.y, (y, columns) => [y === start.y ? start.x : 0, y === end.y ? end.x : columns]);
    // The terminal does not say which of the two shapes the selection has.
    if (same(written(run, raw, false), this.held)) {
      return plain(written(run, seen, false));
    }
    const [from, to] = [Math.min(start.x, end.x), Math.max(start.x, end.x)];
    return plain(written(this.spans(start.y, end.y, () => [from, to]), seen, true));
  }

  /** Ends the selection. */
  clear(): void {
    this.terminal.clearSelection();
  }

  /**
   * The user selected something, or nothing any more. The terminal says so
   * itself, but not when the same place is selected again after it was
   * cleared: the page calls this as a button of the mouse comes up.
   */
  looks(): void {
    const { held } = this;
    this.held = this.terminal.getSelection();
    this.shape = shape(this.terminal);
    if ((held === "") !== (this.held === "")) {
      this.changed();
    }
  }

  /** Ends a selection whose cells show something else by now. */
  private checks(): void {
    if (this.held !== "" && this.terminal.getSelection() !== this.held) {
      this.clear();
    }
  }

  private spans(first: number, last: number, columns: (row: number, columns: number) => [number, number]): Span[] {
    const spans: Span[] = [];
    for (let row = first; row <= last; row += 1) {
      const line = this.terminal.buffer.active.getLine(row) as IBufferLine;
      const [from, to] = columns(row, line.length);
      spans.push({ line, from, to });
    }
    return spans;
  }
}

/** The shape of the selection, wherever its rows have moved to. None when nothing is selected. */
function shape(terminal: Selectable): string | undefined {
  const place = terminal.getSelectionPosition();
  return place && [place.start.x, place.end.x, place.end.y - place.start.y].join();
}

/** Whether `one` and `other` are one text, but for how their lines and their spaces are written. */
function same(one: string, other: string): boolean {
  const lines = (text: string) => text.replace(/\u00a0/g, " ").split(/\r?\n/).map((line) => line.trimEnd());
  return lines(one).join("\n") === lines(other).join("\n");
}
