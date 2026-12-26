// Draws the annotations drawer, under the session in the wide layout, and
// hears what the user does in it (resolutions #916, #1138 and #1139, items 32
// and 33; WANN-01 to WANN-04 of the web monitor acceptance documents). It is
// no panel: the session above it stays live and can be used. What it holds
// and when that is saved is annotating.ts's, what a field takes
// annotation-text.ts's, the picker of the colour colour-picker.ts's, and its
// height drawer-height.ts's.
//
// In the phone layout it is a sheet instead, which is a panel (sheet.ts), as
// high as what it holds (item 13; WANN-08). It is the same part of the
// document, with the same fields, in both layouts.
import { Annotating, NOBODY } from "./annotating";
import { type Annotation, Entry, TYPED, type Typed } from "./annotation-text";
import { ColourPicker } from "./colour-picker";
import { edge } from "./colours";
import { type DrawerHeight, LEAST, most } from "./drawer-height";
import { type Dragged, hearsEdge, measures } from "./edge";
import { STEP } from "./layout";
import type { Result, Row } from "./messages";
import { NoteHeight } from "./note-height";
import { hearsPlain } from "./plain-keys";
import { full } from "./rows";
import type { Colour } from "./swatches";
import { plain, sink } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the drawer asks of the view. */
export type Around = Pick<Dragged, "holds" | "draws"> & {
  /** The user closes the drawer. */
  closes(): void;
  /** Whether a panel covers the drawer. */
  covered(): boolean;
};

/** The height of the session's column, of which the drawer has a part. */
const column = () => element("view").clientHeight;

/** Shows `text` in `host`. A screen reader is told when it changes, and not when it is told again. Whether it is another one. */
function says(host: HTMLElement, text: string): boolean {
  const news = host.textContent !== text;
  if (news) {
    host.textContent = text;
  }
  return news;
}

/** The same for what a session, its machine or the web monitor says: `text` is shown in `host` as its characters. */
function shows(host: HTMLElement, text: string): boolean {
  const news = host.textContent !== text;
  if (news) {
    plain(host, "annotations", text);
  }
  return news;
}

export class AnnotationsDrawer {
  private readonly host = element("annotations-drawer");
  private readonly fields = {
    // What each holds is written by its entry (annotation-text.ts): a session's text, or what the user typed.
    name: sink(element("annotations-name") as HTMLInputElement, "annotations-field"),
    note: sink(element("annotations-note") as HTMLTextAreaElement, "annotations-field"),
  };
  private readonly entries = {
    name: new Entry("name", this.fields.name),
    note: new Entry("note", this.fields.note),
  };
  private readonly picker: ColourPicker;
  private readonly noteHeight = new NoteHeight(this.fields.note);
  /** Whether it is a drawer, and not a sheet. */
  private wide = true;
  /** The field that had the keyboard last. */
  private last: Annotation = "name";
  /** Whether the keyboard is in the picker, also while the window has lost it. */
  private picking = false;
  /** Whether an input method is at work on a field, whose text is nobody else's until it is done. */
  private composing = false;

  /** `annotating` outlives the drawer, with what the user typed and is not saved. */
  constructor(
    private annotating: Annotating,
    private readonly around: Around,
    private readonly height: DrawerHeight,
    signal: AbortSignal,
  ) {
    this.picker = this.picks(signal);
    for (const field of TYPED) {
      this.hears(field, signal);
    }
    this.hearsKeys(signal);
    this.hearsLeaving(signal);
    element("close-annotations").addEventListener("click", () => around.closes(), { signal });
    // An on-screen keyboard leaves the sheet less room, or the note takes more: the field that is edited stays in sight.
    const room = new ResizeObserver(() => this.wide || this.at?.scrollIntoView({ block: "nearest" }));
    room.observe(element("annotations-fields"));
    signal.addEventListener("abort", () => room.disconnect());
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
  enter(field: Annotation = this.last): void {
    (field === "colour" ? this.picker : this.fields[field]).focus();
  }

  /** The user closes the drawer. Whether it goes, at once or when all is saved, or else warns. */
  closes(): boolean {
    return this.annotating.closes();
  }

  /** The user goes elsewhere, for which the drawer is to go once all is saved. */
  leaves(): void {
    this.annotating.leaves();
  }

  /** The field with the keyboard has what is stored again, or the colour from when the keyboard came to it. Not where nothing can be changed. */
  reverts(): void {
    if (this.annotating.barred !== undefined) {
      return;
    }
    if (this.picker.focused) {
      this.annotating.recolours();
      this.around.draws();
    }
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

  /** Discards everything it holds, for good. What the user typed and is not saved is left to `annotating`, and nothing of it to the document. */
  close(): void {
    this.composing = false;
    this.annotating.empties();
    this.annotating = new Annotating(NOBODY);
    this.shows();
  }

  /** Draws the drawer of the `wide` layout, or the sheet of the other. The sessions are `rows`, of which `selected` is selected. */
  draw(rows: readonly Row[], selected: string | null, lost: boolean, wide: boolean): void {
    const { annotating, host } = this;
    annotating.told(rows, selected, lost, wide);
    this.wide = wide;
    host.hidden = annotating.session === undefined;
    const room = column();
    const height = this.height.in(room);
    host.style.height = wide ? `${height}px` : "";
    measures(element("annotations-edge"), LEAST, height, most(room));
    for (const [name, value] of Object.entries({ role: "dialog", "aria-modal": "true" })) {
      if (wide) {
        host.removeAttribute(name);
      } else {
        host.setAttribute(name, value);
      }
    }
    this.shows();
    this.noteHeight.draw(!wide);
  }

  /** Shows the annotations of its session, or nothing of any. */
  private shows(): void {
    const { annotating, composing, entries, fields } = this;
    const { row, barred } = annotating;
    shows(element("annotations-machine"), row?.machine ?? "");
    shows(element("annotations-label"), row ? full(row) : "");
    element("annotations-label").style.color = edge(row?.colour ?? null);
    this.host.style.setProperty("--edge", edge(row?.colour ?? null));
    for (const field of TYPED) {
      if (!composing) {
        entries[field].shows(annotating.value(field));
      }
      fields[field].readOnly = annotating.goes || barred !== undefined;
      element(`revert-${field}`).hidden = !annotating.changed(field) || barred !== undefined;
      says(element(`unsaved-${field}`), annotating.marked(field) ? "Not saved" : "");
    }
    element("annotations-colour").setAttribute("aria-disabled", `${barred !== undefined}`);
    this.picker.draw(annotating.colour);
    element("revert-colour").hidden = !annotating.recoloured || barred !== undefined;
    const line = element("annotations-says");
    if (shows(line, annotating.says) && !this.wide) {
      // It says why the sheet stays, and may be under its lower edge.
      line.scrollIntoView({ block: "nearest" });
    }
  }

  /** The picker of the colour. Has what is chosen in it heard, and its Revert. */
  private picks(signal: AbortSignal): ColourPicker {
    const host = element("annotations-colour");
    const { annotating, around } = this;
    const entered = () => {
      this.last = "colour";
      if (!this.picking) {
        annotating.picks();
      }
      this.picking = true;
      around.draws();
    };
    const chooses = (colour: Colour) => {
      annotating.chooses(colour);
      around.draws();
    };
    host.addEventListener("focus", entered, { signal });
    element("revert-colour").addEventListener("click", () => this.reverts(), { signal });
    return new ColourPicker(host, element("annotations-colour-name"), chooses, signal);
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
    // An input method's text is in the field before it is done.
    input.addEventListener("input", () => this.noteHeight.draw(!this.wide), { signal });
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
    // A sheet closes as every panel does, which hears its key too.
    hearsPlain(this.host, { Escape: ({ repeat }) => this.wide && !repeat && this.around.closes() }, signal);
    // It is the Next of an on-screen keyboard too, which a finger's colour needs none of.
    hearsPlain(this.fields.name, { Enter: () => this.enter(this.wide ? "colour" : "note") }, signal);
    hearsPlain(element("annotations-colour"), { Enter: () => this.enter("note") }, signal);
    const grows = (by: number) => () => {
      this.height.grow(by, column());
      this.around.draws();
    };
    hearsPlain(element("annotations-edge"), { ArrowUp: grows(STEP), ArrowDown: grows(-STEP) }, signal);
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
        this.picking = false;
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
    // field that had it last, or leaves it where it is in the drawer. In the
    // sheet it would bring up an on-screen keyboard that was put away.
    host.addEventListener(
      "mousedown",
      (event) => {
        if (!(event.target as Element).closest("input, textarea, label, button, [tabindex]")) {
          event.preventDefault();
          if (this.wide && !this.at) {
            this.enter();
          }
        }
      },
      { signal },
    );
  }
}
