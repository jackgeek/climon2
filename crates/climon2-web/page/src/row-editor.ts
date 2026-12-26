// Draws the tab Key row of Settings, and hears it (WUI-12): the keys of the
// row and those that are not in it, each a button in a cell of one size, so
// that a dragged key lands where the finger is, and the buttons that do what
// a drag does. What each does is row-editing.ts's. The faces of the keys are
// those of the row itself (key-row.ts).
//
// Each of the two groups is one stop for Tab, and the arrow keys go from key
// to key in it: behind a picked key the next stop is what can be done with it.
import { face } from "./key-row";
import { turned } from "./panels";
import { type Over, RowEditing } from "./row-editing";

const element = (id: string) => document.getElementById(id) as HTMLElement;

const ROW = "editor-row";
const SPARE = "editor-spare";

/** The cell that `target` is in, if it is in one. */
const cellAt = (target: Element | null) => target?.closest<HTMLElement>("#pane-key-row [data-key]");

/** Has the keys `cells` in `group`, in their order. A cell that is there already is not moved. */
function fills(group: HTMLElement, cells: readonly HTMLElement[]): void {
  for (const [at, cell] of cells.entries()) {
    if (group.children[at] !== cell) {
      group.insertBefore(cell, group.children[at] ?? null);
    }
  }
  while (group.children.length > cells.length) {
    group.lastElementChild?.remove();
  }
}

/** Has one of `cells` reached with Tab: the one that was, or the first. */
function stops(cells: readonly HTMLElement[], last: HTMLElement | undefined): void {
  const stop = last && cells.includes(last) ? last : cells[0];
  for (const cell of cells) {
    cell.tabIndex = cell === stop ? 0 : -1;
  }
}

export class RowEditor {
  private readonly editing: RowEditing;
  private readonly cells = new Map<string, HTMLButtonElement>();
  /** The cell of each group that had the keyboard last. */
  private readonly last = new Map<string, HTMLElement>();

  /** `save` saves a row, and has the page drawn. */
  constructor(
    save: (row: string[]) => void,
    private readonly signal: AbortSignal,
  ) {
    this.editing = new RowEditing((name) => face(name).called, save);
    const { editing } = this;
    const presses = { "editor-left": () => editing.moves("left"), "editor-right": () => editing.moves("right") };
    const others = { "editor-turn": () => editing.turns(), "editor-reset": () => editing.resets() };
    for (const [id, press] of Object.entries({ ...presses, ...others })) {
      element(id).addEventListener("click", () => this.does(press), { signal });
    }
    for (const group of [ROW, SPARE]) {
      element(group).addEventListener("focusin", ({ target }) => this.reached(group, target as HTMLElement), { signal });
      element(group).addEventListener("keydown", (event) => this.key(event), { signal });
    }
    this.hearsPointers();
  }

  /** Draws the editor of `row` if it is `shown`, and nothing if not. */
  draw(shown: boolean, row: readonly string[]): void {
    if (shown) {
      this.editing.told(row);
      this.draws();
    } else {
      this.editing.leaves();
      fills(element(ROW), []);
      fills(element(SPARE), []);
      element("editor-says").textContent = "";
    }
  }

  private draws(): void {
    const { row, spare, picked, dragged, says, adds, can } = this.editing;
    const focused = document.activeElement as HTMLElement;
    for (const [id, names] of [[ROW, row], [SPARE, spare]] as const) {
      const cells = names.map((name) => this.cell(name));
      fills(element(id), cells);
      stops(cells, this.last.get(id));
    }
    // A cell that was moved in the document has lost the keyboard by that.
    if (focused.isConnected && focused !== document.activeElement) {
      focused.focus({ preventScroll: true });
    }
    for (const [name, cell] of this.cells) {
      cell.setAttribute("aria-pressed", `${name === picked}`);
      cell.classList.toggle("dragged", name === dragged);
    }
    element("pane-key-row").classList.toggle("dragging", dragged !== undefined);
    element("editor-full").hidden = spare.length > 0;
    element("editor-turn").textContent = adds ? "Add to the row" : "Take out of the row";
    for (const [does, able] of Object.entries(can)) {
      // One that was disabled would lose the keyboard as it is pressed.
      element(`editor-${does}`).setAttribute("aria-disabled", `${!able}`);
    }
    // Written anew, the same words would be read out again.
    if (element("editor-says").textContent !== says) {
      element("editor-says").textContent = says;
    }
  }

  /** The cell of the key `name`, made once. */
  private cell(name: string): HTMLButtonElement {
    const made = this.cells.get(name);
    if (made) {
      return made;
    }
    const cell = document.createElement("button");
    const { shows, called, label } = face(name);
    cell.type = "button";
    cell.dataset.key = name;
    cell.title = called;
    cell.setAttribute("aria-label", label);
    cell.classList.toggle("button", typeof shows !== "string");
    cell.append(shows);
    // The browser counts no click where a keyboard pressed it.
    cell.addEventListener("click", ({ detail }) => this.does(() => this.editing.taps(name, detail > 0)), {
      signal: this.signal,
    });
    this.cells.set(name, cell);
    return cell;
  }

  private does(change: () => void): void {
    change();
    this.draws();
  }

  /** The keyboard came to `cell` of `group`, which Tab reaches from now on. */
  private reached(group: string, cell: HTMLElement): void {
    this.last.set(group, cell);
    stops([...element(group).children] as HTMLElement[], cell);
  }

  /** The arrow keys, Home and End go from cell to cell. */
  private key(event: KeyboardEvent): void {
    const { ctrlKey, altKey, metaKey, shiftKey, key, target } = event;
    const cell = target as HTMLElement;
    const to = turned([...(cell.parentElement as HTMLElement).children] as HTMLElement[], cell, key);
    if (to && !(ctrlKey || altKey || metaKey || shiftKey)) {
      event.preventDefault();
      to.focus();
    }
  }

  /** Has a drag heard. The cell moves in the document under the pointer, so the document hears the rest of it. */
  private hearsPointers(): void {
    const { editing, signal } = this;
    element("pane-key-row").addEventListener(
      "pointerdown",
      ({ target, pointerId, isPrimary, button, clientX, clientY }) => {
        const name = cellAt(target as Element)?.dataset.key;
        if (name !== undefined && isPrimary && button === 0) {
          editing.touches(pointerId, name, clientX, clientY);
        }
      },
      { signal },
    );
    document.addEventListener(
      "pointermove",
      ({ pointerId, clientX, clientY }) => {
        if (editing.drags(pointerId, clientX, clientY)) {
          const over = this.over(clientX, clientY);
          this.does(() => over && editing.holds(over));
        }
      },
      { signal },
    );
    // A drag that ends in motion is a fling to a browser, which then takes the
    // next tap for what stops it. One whose moves are used up is none.
    element("pane-key-row").addEventListener(
      "touchmove",
      (event) => {
        if (editing.dragged !== undefined) {
          event.preventDefault();
        }
      },
      { passive: false, signal },
    );
    document.addEventListener("pointerup", ({ pointerId }) => this.ends(() => editing.lifts(pointerId)), { signal });
    document.addEventListener("pointercancel", ({ pointerId }) => this.ends(() => editing.cancels(pointerId)), { signal });
  }

  /** A pointer is up. Nothing is drawn unless it dragged a key. */
  private ends(end: () => void): void {
    const { dragged } = this.editing;
    end();
    if (dragged !== undefined) {
      this.draws();
    }
  }

  /** What of the editor is at a place, if something is where a key can go. */
  private over(x: number, y: number): Over | undefined {
    const at = document.elementFromPoint(x, y);
    if (at?.closest(`#${SPARE}, #editor-full`)) {
      return "spare";
    }
    const key = cellAt(at)?.dataset.key;
    if (key !== undefined) {
      return { key };
    }
    return at?.closest(`#${ROW}`) ? "row" : undefined;
  }
}
