// What the annotations drawer holds, and when it is saved (resolution #1138,
// items 4 to 9 and 14 to 16; WANN-01, WANN-02 and WANN-04 of the web monitor
// acceptance documents). Nothing here draws or knows where the keyboard is:
// annotations-drawer.ts says when a field was left.
//
// The drawer is on one session. It follows the selection when it was opened
// on the selected session, or else is there for one row and closes when the
// keyboard leaves it. A field has a draft while its text differs from what
// is stored, or is being saved. A draft goes to the web monitor when its
// field is left, and every draft when the drawer is to go: to another
// session, or away. It goes once all is saved, and until then takes no more
// text. A save that fails gives the draft back, with why, and the drawer
// stays until the user has settled it. The session above it never waits.
//
// In the phone layout the drawer is a sheet over the session. It stays on
// its session, whichever is selected, and goes once that one is gone.
//
// The colour is colouring.ts's. The drawer waits for it as for a text, but a
// colour that was not saved leaves nothing to settle: a drawer that was to go
// goes, and the user is told over the session.
import { type Annotation, TYPED, type Typed } from "./annotation-text";
import { Colouring } from "./colouring";
import type { Result, Row } from "./messages";
import { full } from "./rows";
import type { Colour } from "./swatches";

type Values = Record<Typed, string>;

/** A save that is not answered yet. */
type Save = { id: number; field: Typed; value: string };

/** Where the drawer goes: to the session of `row`, and with the selection from there or not, or away. */
type Goal = { row?: Row; follows?: boolean };

const AWAY: Goal = {};

/** What the page calls each field. */
const NAMES: Record<Annotation, string> = { name: "Name", colour: "Colour", note: "Note" };

/** What the drawer asks of the page. */
export type Around = {
  /** Whether what the user just did is thrown away, for the connection is lost. The user is told so. */
  thrown(): boolean;
  /** Has the `field` of `session` hold `value`, or nothing: the request's number. */
  save(session: string, field: Annotation, value: string | null): number;
  /** Tells the user `text`, over the session. */
  says(text: string): void;
};

/** The texts of the annotations of `row`. */
function texts(row: Row | undefined): Values {
  return { name: row?.name ?? "", note: row?.note ?? "" };
}

/** Why what the page calls `name` was not saved, by the web monitor's words. They never hold the text. */
function why(name: string, { code, text }: NonNullable<Result["error"]>): string {
  const reason = code === "gone" ? "Session no longer exists" : text;
  return reason === null ? `${name} not saved` : `${name} not saved: ${reason}`;
}

export class Annotating {
  /** The session that the drawer is on, as it was listed last. None while the drawer is closed. */
  row: Row | undefined;
  private follows: boolean | undefined;
  /** Where the drawer goes once all is saved. */
  private goal: Goal | undefined;
  private selected: string | null = null;
  /** What is stored, and what the session's row said last, which may come after the answer to a save. */
  private stored = texts(undefined);
  private heard = texts(undefined);
  private drafts: Partial<Values> = {};
  private asked: Save[] = [];
  /** Why a field was not saved. */
  private readonly wrong = new Map<Typed, string>();

  private readonly colouring = new Colouring((colour) => this.around.save((this.row as Row).session, "colour", colour));

  constructor(private readonly around: Around) {}

  /** The colour that the picker is on. */
  get colour(): Colour {
    return this.colouring.now;
  }

  /** The text of `field` as the user has it. */
  value(field: Typed): string {
    return this.drafts[field] ?? this.settled(field);
  }

  /** Whether `field` has a draft, which Revert would discard. */
  changed(field: Typed): boolean {
    return this.drafts[field] !== undefined;
  }

  /** Whether the colour is another one than when the keyboard came to the picker, which Revert would choose. */
  get recoloured(): boolean {
    return this.colouring.reverted !== undefined;
  }

  /** Whether the drawer is about to go, and takes no more text. */
  get goes(): boolean {
    return this.goal !== undefined;
  }

  /** What the user is told, a line for each field that was not saved. */
  get says(): string {
    const { error } = this.colouring;
    return [...this.wrong.values(), ...(error ? [why(NAMES.colour, error)] : [])].join("\n");
  }

  /** The drawer opens on the session of `row`, which is the selected one if it `follows` the selection. */
  opens(row: Row, follows: boolean): void {
    if (row.session === this.row?.session) {
      this.goal = undefined;
      this.follows = follows;
    } else {
      this.leaves({ row, follows });
    }
  }

  /** The user closes the drawer. Whether it goes, at once or when all is saved: not with a draft that cannot be saved now. */
  closes(): boolean {
    return this.leaves(AWAY);
  }

  /** The keyboard left the drawer: one that is there for one row closes. */
  left(): void {
    if (!this.follows) {
      this.closes();
    }
  }

  /** Discards everything it holds. */
  forgets(): void {
    this.asked = [];
    this.takes(AWAY);
  }

  /** The user has changed `field` to `text`. */
  types(field: Typed, text: string): void {
    if (text === this.settled(field)) {
      this.reverts(field);
    } else {
      this.drafts[field] = text;
    }
  }

  /** The keyboard came to the picker, from another place of the page. */
  picks(): void {
    this.colouring.enters();
  }

  /** The user chose `colour`, which is saved at once. Not while the connection is lost, nor for a session that the drawer is about to leave. */
  chooses(colour: Colour): void {
    if (colour !== this.colour && !this.goes && !this.around.thrown()) {
      this.colouring.chooses(colour);
    }
  }

  /** The colour from when the keyboard came to the picker is chosen again. */
  recolours(): void {
    const { reverted } = this.colouring;
    if (reverted !== undefined) {
      this.chooses(reverted);
    }
  }

  /** `field` has what is stored again. */
  reverts(field: Typed): void {
    delete this.drafts[field];
    this.wrong.delete(field);
  }

  /** The keyboard left `field`, which is saved if it was changed. */
  saves(field: Typed): void {
    if (this.changed(field) && !this.around.thrown()) {
      this.asks(field);
    }
  }

  /** The sessions are `rows` now, of which `selected` is selected. While the connection is `lost` no save is answered. Only in the `wide` layout does the drawer go with the selection. */
  told(rows: readonly Row[], selected: string | null, lost: boolean, wide: boolean): void {
    const turned = selected !== this.selected;
    this.selected = selected;
    if (lost) {
      this.loses();
    }
    const at = (session: string | null) => rows.find((row) => row.session === session);
    const { row } = this;
    if (row) {
      const now = at(row.session);
      this.hears(now);
      if (turned || this.saved) {
        this.strays(row, now, at(selected), wide);
      }
    }
  }

  /** The web monitor answered a request. */
  answered(result: Result): void {
    if (this.colouring.answered(result)) {
      this.uncoloured();
    }
    this.texted(result);
    this.arrives();
  }

  /** The colour was not saved. In a drawer that is to go nobody would read why. */
  private uncoloured(): void {
    const { row, colouring } = this;
    if (this.goes) {
      this.around.says(why(`${NAMES.colour} of ${full(row as Row)}`, colouring.error as NonNullable<Result["error"]>));
    }
  }

  /** The web monitor answered a request, which may be the save of a text. */
  private texted({ id, error }: Result): void {
    const save = this.asked.find((save) => save.id === id);
    if (save) {
      const { field, value } = save;
      const text = this.value(field);
      this.asked = this.asked.filter((other) => other !== save);
      if (error) {
        this.fails(field, text, why(NAMES[field], error));
      } else {
        this.stored[field] = value;
        this.wrong.delete(field);
      }
    }
  }

  /** Whether nothing is unsaved, nor waits for its answer. */
  private get saved(): boolean {
    return this.asked.length === 0 && this.colouring.saved && !TYPED.some((field) => this.changed(field));
  }

  /** What `field` has without a draft: what is being saved, or else what is stored. */
  private settled(field: Typed): string {
    return this.asked.findLast((save) => save.field === field)?.value ?? this.stored[field];
  }

  private asks(field: Typed): void {
    const value = this.value(field);
    const { session } = this.row as Row;
    delete this.drafts[field];
    this.asked.push({ id: this.around.save(session, field, value || null), field, value });
  }

  /** A save of `field` came to nothing, as `reason` says: the user has its `text` as a draft again, unless a later save of it waits. */
  private fails(field: Typed, text: string, reason: string): void {
    this.types(field, text);
    if (this.changed(field)) {
      this.goal = undefined;
      this.wrong.set(field, reason);
    }
  }

  /** The connection is lost, and with it the answers. What was being saved is a draft again. */
  private loses(): void {
    const had = TYPED.map((field) => this.value(field));
    this.asked = [];
    this.colouring.drops();
    this.goal = undefined;
    for (const [at, field] of TYPED.entries()) {
      this.types(field, had[at]);
    }
  }

  /** The session of the drawer is listed as `row`, if it is. What another client stored takes the place of a draft, with no word of it (owner, on #1455). */
  private hears(row: Row | undefined): void {
    if (!row) {
      return;
    }
    this.row = row;
    this.colouring.hears(row.colour);
    const now = texts(row);
    for (const field of TYPED) {
      if (now[field] !== this.heard[field]) {
        this.heard[field] = now[field];
        this.replaces(field, now[field]);
      }
    }
  }

  private replaces(field: Typed, value: string): void {
    const news = value !== this.stored[field];
    this.stored[field] = value;
    // While a save waits, the last one wins, which is that.
    if (news && !this.asked.some((save) => save.field === field)) {
      this.reverts(field);
    }
  }

  /** The drawer, on the session of `row`, may be on another one than it is to be: its own is listed as `now` and the selected one as `selected`, if they are. */
  private strays({ session }: Row, now: Row | undefined, selected: Row | undefined, wide: boolean): void {
    if (this.goal === AWAY) {
      return;
    }
    if (this.follows && wide) {
      this.follow(session, selected);
    } else if (!now) {
      this.closes();
    }
  }

  private follow(session: string, selected: Row | undefined): void {
    if (this.selected === null) {
      this.closes();
    } else if (selected && this.selected !== session) {
      this.leaves({ row: selected, follows: true });
    }
  }

  /** Every draft is saved, and then the drawer goes to `goal`. Whether it will. */
  private leaves(goal: Goal): boolean {
    const drafts = TYPED.filter((field) => this.changed(field));
    if (drafts.length > 0 && this.around.thrown()) {
      return false;
    }
    for (const field of drafts) {
      this.asks(field);
    }
    this.goal = goal;
    this.arrives();
    return true;
  }

  /** Goes where the drawer is to go, if all is saved. */
  private arrives(): void {
    if (this.goal && this.saved) {
      this.takes(this.goal);
    }
  }

  /** The drawer is at `goal` now, with nothing of where it was. */
  private takes({ row, follows }: Goal): void {
    this.row = row;
    this.follows = follows;
    this.goal = undefined;
    this.stored = texts(row);
    this.heard = texts(row);
    this.colouring.starts(row?.colour ?? null);
    this.drafts = {};
    this.wrong.clear();
  }
}
