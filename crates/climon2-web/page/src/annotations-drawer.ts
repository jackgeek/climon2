// Draws the annotations drawer, under the session in the wide layout, and
// hears what the user does in it (resolutions #916, #1138 and #1139, items 32
// and 33; WANN-01 to WANN-04 of the web monitor acceptance documents). It is
// no panel: the session above it stays live and can be used. What it holds
// and when that is saved is annotating.ts's, what a field takes
// annotation-text.ts's, and its height drawer-height.ts's.
//
// To add a field, give it its place in the document beside the two that are
// typed, and draw it in `draw`. In the phone layout the drawer is hidden, and
// what it holds stays (#1406 has the sheet that shows it there).
import { type Around as Saving, Annotating } from "./annotating";
import { Entry, TYPED, type Typed } from "./annotation-text";
import { edge } from "./colours";
import type { DrawerHeight } from "./drawer-height";
import { type Dragged, hearsEdge } from "./edge";
import { STEP } from "./layout";
import type { Result, Row } from "./messages";
import { full } from "./rows";
import { isTaken } from "./typing";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the drawer asks of the view. */
export type Around = Saving &
  Pick<Dragged, "holds" | "draws"> & {
    /** The user closes the drawer. */
    closes(): void;
    /** Whether a panel covers the drawer. */
    covered(): boolean;
  };

/** The height of the session's column, of which the drawer has a part. */
const column = () => element("view").clientHeight;

/** Shows `text` in `host`. A screen reader is told when it changes, and not when it is told again. */
function says(host: HTMLElement, text: string): void {
  if (host.textContent !== text) {
    host.textContent = text;
  }
}

export class AnnotationsDrawer {
  private readonly host = element("annotations-drawer");
  private readonly annotating: Annotating;
  private readonly fields = {
    name: element("annotations-name") as HTMLInputElement,
    note: element("annotations-note") as HTMLTextAreaElement,
  };
  private readonly entries = {
    name: new Entry("name", this.fields.name),
    note: new Entry("note", this.fields.note),
  };
  /** The field that had the keyboard last. */
  private last: Typed = "name";
  /** Whether an input method is at work on a field, whose text is nobody else's until it is done. */
  private composing = false;

  constructor(
    private readonly around: Around,
    private readonly height: DrawerHeight,
    signal: AbortSignal,
  ) {
    this.annotating = new Annotating(around);
    for (const field of TYPED) {
      this.hears(field, signal);
    }
    this.hearsKeys(signal);
    this.hearsLeaving(signal);
    element("close-annotations").addEventListener("click", () => around.closes(), { signal });
    const bottom = () => element("view").getBoundingClientRect().top + column();
    const drags = ({ clientY }: PointerEvent) => height.drag(bottom() - clientY, column());
    const { holds, draws } = around;
    hearsEdge(element("annotations-edge"), { drags, drops: () => height.drop(), cancels: () => height.cancel(), holds, draws }, signal);
  }

  /** Whether the drawer shows. */
  get shown(): boolean {
    return !this.host.hidden;
  }

  /** What of the drawer has the keyboard, if something does. A browser names a field that was hidden for a while longer. */
  get at(): Element | undefined {
    const { activeElement } = document;
    return this.shown && this.host.contains(activeElement) ? (activeElement as Element) : undefined;
  }

  /** The drawer opens on the session of `row`, and follows the selection from there or not. Once it is drawn it can be entered. */
  opens(row: Row, follows: boolean): void {
    this.annotating.opens(row, follows);
  }

  /** Gives `field` the keyboard, or the one that had it last. */
  enter(field: Typed = this.last): void {
    this.fields[field].focus();
  }

  /** The drawer is to close. Whether it does, at once or when all is saved. */
  closes(): boolean {
    return this.annotating.closes();
  }

  /** The field with the keyboard has what is stored again. */
  reverts(): void {
    const field = TYPED.find((field) => this.fields[field] === document.activeElement);
    if (field) {
      this.annotating.reverts(field);
      this.around.draws();
    }
  }

  /** The web monitor answered a request. */
  answered(result: Result): void {
    this.annotating.answered(result);
  }

  /** Discards everything it holds of a session. */
  close(): void {
    this.composing = false;
    this.annotating.forgets();
    this.shows(undefined);
  }

  /** Draws the drawer, where the layout is `wide`. The sessions are `rows`, of which `selected` is selected. */
  draw(rows: readonly Row[], selected: string | null, lost: boolean, wide: boolean): void {
    const { annotating, host } = this;
    annotating.told(rows, selected, lost);
    const { row } = annotating;
    host.hidden = !row || !wide;
    host.style.height = `${this.height.in(column())}px`;
    this.shows(row);
  }

  /** Shows the annotations of `row`, or nothing of any session. */
  private shows(row: Row | undefined): void {
    const { annotating, composing, entries, fields } = this;
    says(element("annotations-machine"), row?.machine ?? "");
    says(element("annotations-label"), row ? full(row) : "");
    element("annotations-label").style.color = edge(row?.colour ?? null);
    this.host.style.setProperty("--edge", edge(row?.colour ?? null));
    for (const field of TYPED) {
      if (!composing) {
        entries[field].shows(annotating.value(field));
      }
      fields[field].readOnly = annotating.goes;
      element(`revert-${field}`).hidden = !annotating.changed(field);
    }
    says(element("annotations-says"), annotating.says);
  }

  /** Has what is typed and pasted into `field` heard, and its Revert. */
  private hears(field: Typed, signal: AbortSignal): void {
    const input: HTMLInputElement | HTMLTextAreaElement = this.fields[field];
    const entry = this.entries[field];
    const changed = () => {
      this.annotating.types(field, entry.text);
      this.around.draws();
    };
    const done = () => {
      this.composing = false;
      entry.changed();
      changed();
    };
    input.addEventListener("focus", () => (this.last = field), { signal });
    input.addEventListener("compositionstart", () => (this.composing = true), { signal });
    input.addEventListener("compositionend", done, { signal });
    input.addEventListener("input", () => this.composing || done(), { signal });
    input.addEventListener(
      "paste",
      (event) => {
        // A listener of a field hears no other event by this name.
        const { clipboardData } = event as ClipboardEvent;
        event.preventDefault();
        if (!input.readOnly) {
          entry.pastes(clipboardData?.getData("text/plain") ?? "");
          changed();
        }
      },
      { signal },
    );
    element(`revert-${field}`).addEventListener("click", () => this.reverts(), { signal });
  }

  private hearsKeys(signal: AbortSignal): void {
    const keys = (host: HTMLElement, does: Record<string, (() => void) | undefined>) =>
      host.addEventListener(
        "keydown",
        (event) => {
          const { key, ctrlKey, altKey, metaKey, shiftKey } = event;
          const run = does[key];
          if (run && !isTaken(event) && !(ctrlKey || altKey || metaKey || shiftKey)) {
            event.preventDefault();
            run();
          }
        },
        { signal },
      );
    keys(this.host, { Escape: () => this.around.closes() });
    keys(this.fields.name, { Enter: () => this.enter("note") });
    const grows = (by: number) => () => {
      this.height.grow(by, column());
      this.around.draws();
    };
    keys(element("annotations-edge"), { ArrowUp: grows(STEP), ArrowDown: grows(-STEP) });
  }

  /** Has it heard that the keyboard leaves a field, and the drawer. */
  private hearsLeaving(signal: AbortSignal): void {
    const { host, annotating, around } = this;
    host.addEventListener(
      "focusout",
      ({ target, relatedTarget }) => {
        if (document.activeElement === target) {
          // The window lost the keyboard, and the field has it again with the window.
          return;
        }
        const field = TYPED.find((field) => this.fields[field] === target);
        if (field) {
          annotating.saves(field);
        }
        if (!host.contains(relatedTarget as Node | null) && !around.covered()) {
          annotating.left();
        }
        around.draws();
      },
      { signal },
    );
    // A press on the drawer beside its controls brings the keyboard to the
    // field that had it last, or leaves it where it is in the drawer.
    host.addEventListener(
      "mousedown",
      (event) => {
        if (!(event.target as Element).closest("input, textarea, label, button, [tabindex]")) {
          event.preventDefault();
          if (!this.at) {
            this.enter();
          }
        }
      },
      { signal },
    );
  }
}
