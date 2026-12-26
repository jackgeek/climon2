// Draws the copy panel, a panel over the session, and hears its text, its
// two boxes and its buttons (resolutions #1137 and #1139, item LK37;
// WTERM-08 of the web monitor acceptance documents). What it holds is
// copying.ts's, and the cells of a rectangle copy-grid.ts's.
//
// The document holds the text only while the panel is open, and nothing of
// it goes to the browser's storage. It goes to the clipboard when the user
// presses Copy, or has the browser copy it.
import type { Choices } from "./choices";
import { CopyGrid } from "./copy-grid";
import { type Asks, Copying, readable } from "./copying";
import type { Selection } from "./messages";
import { lines, texts } from "./plain-text";
import type { Taken } from "./snapshot";
import { filled } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the copy panel needs of the page. */
export type Around = {
  snapshots: Asks;
  /** Tells the user `text`, over the session. */
  tells(text: string): void;
};

export class CopyPanel {
  private readonly field = element("copy-text") as HTMLTextAreaElement;
  private readonly strips = element("copy-strips") as HTMLInputElement;
  private readonly boxes = element("copy-boxes") as HTMLInputElement;
  private readonly copying: Copying;
  private readonly grid: CopyGrid;
  /** The rows that the document shows. */
  private drawn: Copying["rows"];
  /** What the user is told of a copy that could not be made. */
  private failed = "";

  /** `close` closes this panel if it is on top. */
  constructor(
    private readonly around: Around,
    private readonly choices: Choices,
    private readonly touch: () => boolean,
    private readonly close: () => void,
    signal: AbortSignal,
  ) {
    this.copying = new Copying(around.snapshots);
    this.grid = new CopyGrid(() => {
      this.failed = "";
      this.says();
    }, signal);
    this.strips.addEventListener(
      "change",
      () => {
        choices.choose("strip_decorations", this.strips.checked);
        this.shows();
      },
      { signal },
    );
    this.boxes.addEventListener("change", () => this.turns(), { signal });
    // The text cannot be changed. In a field that is `readonly` WebKit has no
    // cursor, and the keyboard selects nothing. What an input method writes
    // cannot be refused, and is taken back.
    this.field.addEventListener("beforeinput", (event) => event.preventDefault(), { signal });
    this.field.addEventListener("input", () => this.shows(), { signal });
    element("copy-refresh").addEventListener(
      "click",
      () => {
        this.failed = "";
        this.copying.takes();
        this.says();
      },
      { signal },
    );
    element("copy-copy").addEventListener("click", () => void this.copies(), { signal });
    element("copy-grid").addEventListener(
      "copy",
      (event) => {
        event.preventDefault();
        event.clipboardData?.setData("text/plain", this.chosen);
      },
      { signal },
    );
  }

  /** Shows the panel over the session of `selection`, or nothing of it where it is not `open`. */
  draw(open: boolean, selection: Selection | undefined, lost: boolean): void {
    const { copying } = this;
    copying.shows(open, readable(selection), lost);
    // A touch device brings up no on-screen keyboard for it so.
    this.field.readOnly = this.touch();
    if (this.drawn !== copying.rows) {
      this.drawn = copying.rows;
      this.failed = "";
      element("copy-older").hidden = !copying.older;
      this.shows();
      this.field.setSelectionRange(this.field.value.length, this.field.value.length);
      this.field.scrollTop = this.field.scrollHeight;
      this.grid.holds(this.texts);
    } else if (this.strips.checked !== this.choices.now.strip_decorations) {
      this.shows();
    }
    if (!open && this.boxes.checked) {
      this.boxes.checked = false;
      this.turns();
    }
    this.says();
  }

  /** What was asked for came to `taken`. */
  came(taken: Taken): void {
    this.copying.came(taken);
  }

  /** Shows the text, with decorations or without. */
  private shows(): void {
    this.strips.checked = this.choices.now.strip_decorations;
    filled(this.field, "copy-text", lines(this.drawn ?? [], this.strips.checked));
    this.grid.turns(this.texts);
  }

  /** The rows, with decorations or without, for their cells. */
  private get texts(): string[] {
    return texts(this.drawn ?? [], this.strips.checked);
  }

  /** Shows the lines, or the cells of which a rectangle can be marked. */
  private turns(): void {
    this.field.hidden = this.boxes.checked;
    element("copy-grid").hidden = !this.boxes.checked;
    this.grid.holds(this.texts);
  }

  /** What Copy copies: the rectangle that is marked, or the text that is selected, and all of it where none is. */
  private get chosen(): string {
    const { value, selectionStart, selectionEnd } = this.field;
    return this.boxes.checked ? this.grid.text : value.slice(selectionStart, selectionEnd) || value;
  }

  /** Copies it. The panel closes once the clipboard has it. */
  private async copies(): Promise<void> {
    const { chosen, drawn } = this;
    this.failed = "There is nothing to copy.";
    if (chosen !== "") {
      // Within the user's press, or the browser would refuse it.
      const copied = await navigator.clipboard.writeText(chosen).then(
        () => true,
        () => false,
      );
      if (copied) {
        this.around.tells(`Copied ${chosen.length} characters`);
      }
      if (drawn !== this.drawn) {
        return;
      }
      this.failed = copied ? "" : "The browser did not allow the copy. Select the text and copy it with the browser.";
      if (copied) {
        this.close();
      }
    }
    this.says();
  }

  /** Says what there is to say, and whether Refresh can be pressed. */
  private says(): void {
    element("copy-refresh").setAttribute("aria-disabled", `${!this.copying.armed}`);
    const marked = this.boxes.checked ? this.grid.marks.says(this.touch()) : "";
    for (const [id, says] of [
      ["copy-says", this.failed || this.copying.says],
      ["copy-marked", marked],
    ]) {
      // Written anew, the same words would be read out again.
      if (element(id).textContent !== says) {
        element(id).textContent = says;
      }
    }
  }
}
