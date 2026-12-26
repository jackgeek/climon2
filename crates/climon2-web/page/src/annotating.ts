// What the annotations drawer holds, and when it is saved (resolution #1138,
// items 4 to 9, 14 to 16 and 32 to 39; WANN-01, WANN-02, WANN-04, WANN-05,
// WANN-09 and WANN-10 of the web monitor acceptance documents). Nothing here
// draws or knows where the keyboard is: annotations-drawer.ts says when a
// field was left.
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
// A draft is the user's, and only the user gives it up. It stays while it
// cannot be saved: the connection is lost, the session's annotations cannot be
// changed, or the session is gone. It is marked from then until it is saved,
// and is sent only when its field is left or the drawer closes. What
// was stored meanwhile becomes what Revert gives and does not take its place,
// as it does while the user could have saved it. The user who closes the
// drawer over a draft that was not saved is warned, and closes again to
// discard it.
//
// This outlives the drawer's part of the document. Once the page is emptied
// it holds the drafts and the reference of their session, and nothing that
// the web monitor told (web-view.ts).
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
import { undirected } from "./supplied";

type Values = Record<Typed, string>;

/** A save that is not answered yet. */
type Save = { id: number; field: Typed; value: string };

/** Where the drawer goes: to the session of `row`, and with the selection from there or not, or away. */
type Goal = { row?: Row; follows?: boolean };

const AWAY: Goal = {};
/** Away, as the user asked. */
const CLOSED: Goal = {};

/** What bars a text while the connection is lost. The user is told by the lost-connection bar. */
const LOST = Symbol();
/** What is said of a session that is not listed any more. */
const GONE = "Session no longer exists";
/** What the user is told who closes the drawer over a draft that cannot be saved. */
const WARNING = "Not saved. Close again discards it";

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

/** A page of which nothing is asked: that of a drawer which is on no session, and never will be. */
export const NOBODY: Around = { thrown: () => true, save: () => 0, says() {} };

/** The texts of the annotations of `row`. */
function texts(row: Row | undefined): Values {
  return { name: row?.name ?? "", note: row?.note ?? "" };
}

/** Why what the page calls `name` was not saved, by the web monitor's words. They never hold the text. */
function why(name: string, { code, text }: NonNullable<Result["error"]>): string {
  const reason = code === "gone" ? GONE : text;
  return reason === null ? `${undirected(name)} not saved` : `${undirected(name)} not saved: ${undirected(reason)}`;
}

export class Annotating {
  /** The session that the drawer is on. None while the drawer is closed. */
  session: string | undefined;
  /** That session as it was listed last. None once the page was emptied, until it is listed again. */
  row: Row | undefined;
  /** Whether the session is not listed any more. */
  private gone = false;
  /** What kept a text from being saved when the sessions were told last, if something did. */
  private bar: string | symbol | undefined;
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
  /** The fields whose draft, if they have one, could not be saved. */
  private readonly unsaved = new Set<Typed>();
  /** Whether the user was warned that closing again discards the drafts. */
  private warned = false;

  private readonly colouring = new Colouring((colour) => this.around.save(this.session as string, "colour", colour));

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

  /** Every draft, with what the page calls its field. One that the user emptied is a draft too. */
  get held(): { name: string; text: string }[] {
    return TYPED.filter((field) => this.changed(field)).map((field) => ({ name: NAMES[field], text: this.value(field) }));
  }

  /** Whether `field` has a draft that could not be saved. */
  marked(field: Typed): boolean {
    return this.changed(field) && this.unsaved.has(field);
  }

  /** Why nothing of the session can be changed, if it cannot. */
  get barred(): string | undefined {
    return this.gone ? GONE : (this.row?.annotate ?? undefined);
  }

  /** Whether the colour is another one than when the keyboard came to the picker, which Revert would choose. */
  get recoloured(): boolean {
    return this.colouring.reverted !== undefined;
  }

  /** Whether the drawer is about to go, and takes no more text. */
  get goes(): boolean {
    return this.goal !== undefined;
  }

  /** What the user is told: why nothing can be changed, or a line for each field that was not saved, and what closing does. */
  get says(): string {
    const { barred, warned } = this;
    return [...(barred === undefined ? this.wrongs : [barred]), ...(warned ? [WARNING] : [])].join("\n");
  }

  private get wrongs(): string[] {
    const { error } = this.colouring;
    return [...this.wrong.values(), ...(error ? [why(NAMES.colour, error)] : [])];
  }

  /** The drawer opens on the session of `row`, which is the selected one if it `follows` the selection. */
  opens(row: Row, follows: boolean): void {
    if (row.session === this.session) {
      this.goal = undefined;
      this.warned = false;
      this.follows = follows;
    } else {
      this.leaves({ row, follows });
    }
  }

  /**
   * The user closes the drawer. Whether it goes, at once or when all is
   * saved: with a draft that cannot be saved now it stays, and warns. The
   * user who was warned has their drafts discarded.
   */
  closes(): boolean {
    if (this.warned) {
      TYPED.forEach((field) => this.clears(field));
    }
    const goes = this.leaves(CLOSED);
    this.warned = !goes;
    return goes;
  }

  /** The keyboard left the drawer: one that is there for one row closes. */
  left(): void {
    if (!this.follows) {
      this.leaves();
    }
  }

  /** Discards everything it holds. */
  forgets(): void {
    this.asked = [];
    this.takes(AWAY);
  }

  /** Discards everything that the web monitor told. Without a draft that is all: else the drafts stay, and which session they are of. */
  empties(): void {
    const { session, follows, drafts } = this;
    this.forgets();
    if (Object.keys(drafts).length > 0) {
      this.session = session;
      this.follows = follows;
      this.drafts = drafts;
      this.marks(LOST);
    }
  }

  /** The user has changed `field` to `text`. */
  types(field: Typed, text: string): void {
    this.warned = false;
    this.drafted(field, text);
  }

  /** The keyboard came to the picker, from another place of the page. */
  picks(): void {
    this.colouring.enters();
  }

  /** The user chose `colour`, which is saved at once. Not while it cannot be, nor for a session that the drawer is about to leave. */
  chooses(colour: Colour): void {
    if (colour !== this.colour && !this.goes && this.sends()) {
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

  /** The user has `field` be what is stored again. */
  reverts(field: Typed): void {
    this.warned = false;
    this.clears(field);
  }

  /** The keyboard left `field`, which is saved if it was changed. */
  saves(field: Typed): void {
    if (this.changed(field) && this.sends()) {
      this.asks(field);
    }
  }

  /**
   * The sessions are `rows` now, of which `selected` is selected. While the
   * connection is `lost` they are the last that were told, and no save is
   * answered. Only in the `wide` layout does the drawer go with the selection,
   * and not by itself with a draft from when it could not be saved.
   */
  told(rows: readonly Row[], selected: string | null, lost: boolean, wide: boolean): void {
    const turned = selected !== this.selected;
    this.selected = selected;
    if (lost) {
      this.loses();
    } else {
      this.listed(rows, turned, wide);
    }
  }

  /** The sessions are `rows` now, and the selection `turned` to another one, or not. A closed drawer is on none of them, and goes away again at once. */
  private listed(rows: readonly Row[], turned: boolean, wide: boolean): void {
    const at = (session: string | null | undefined) => rows.find((row) => row.session === session);
    const { bar } = this;
    this.hears(at(this.session));
    if (this.saved || (turned && bar === undefined)) {
      this.strays(at(this.selected), wide);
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

  /** `field` has no draft any more. */
  private clears(field: Typed): void {
    delete this.drafts[field];
    this.wrong.delete(field);
    this.unsaved.delete(field);
  }

  /** `field` is `text`, which is a draft unless it is that without one. */
  private drafted(field: Typed, text: string): void {
    if (text === this.settled(field)) {
      this.clears(field);
    } else {
      this.drafts[field] = text;
    }
  }

  /** Marks every draft that there is or comes: none can be saved now, for `bar`. */
  private marks(bar: string | symbol): void {
    this.bar = bar;
    TYPED.forEach((field) => this.unsaved.add(field));
  }

  /** Whether what the user does can be saved now. Where the connection is lost they are told so, and a drawer whose session bars it says why. */
  private sends(): boolean {
    return this.barred === undefined && !this.around.thrown();
  }

  private asks(field: Typed): void {
    const value = this.value(field);
    delete this.drafts[field];
    this.unsaved.delete(field);
    this.warned = false;
    this.asked.push({ id: this.around.save(this.session as string, field, value || null), field, value });
  }

  /** A save of `field` came to nothing, as `reason` says: the user has its `text` as a draft again, unless a later save of it waits. */
  private fails(field: Typed, text: string, reason: string): void {
    this.drafted(field, text);
    if (this.changed(field)) {
      this.warned ||= this.goal === CLOSED;
      this.goal = undefined;
      this.wrong.set(field, reason);
      this.unsaved.add(field);
    }
  }

  /** The connection is lost, and with it the answers. What was being saved is a draft again, whatever is stored: nobody knows that now. */
  private loses(): void {
    for (const { field } of this.asked) {
      this.drafts[field] = this.value(field);
    }
    this.asked = [];
    this.colouring.loses();
    this.goal = undefined;
    this.marks(LOST);
  }

  /** The session of the drawer is listed as `row`, if it is. */
  private hears(row: Row | undefined): void {
    this.gone = !row;
    if (row) {
      this.row = row;
      this.colouring.hears(row.colour);
      this.reads(texts(row));
    }
    const { barred } = this;
    // The user was warned of how it was before.
    this.warned &&= barred === this.bar;
    this.bar = undefined;
    if (barred !== undefined) {
      this.marks(barred);
    }
  }

  /** The session's texts are `now`. What another client stored takes the place of a draft, with no word of it (owner, on #1455), but not of one that could not be saved. */
  private reads(now: Values): void {
    for (const field of TYPED) {
      if (this.bar !== undefined) {
        this.stored[field] = now[field];
        this.drafted(field, this.value(field));
      } else if (now[field] !== this.heard[field]) {
        this.replaces(field, now[field]);
      }
    }
    this.heard = now;
  }

  private replaces(field: Typed, value: string): void {
    const news = value !== this.stored[field];
    this.stored[field] = value;
    // While a save waits, the last one wins, which is that.
    if (news && !this.asked.some((save) => save.field === field)) {
      this.warned = false;
      this.clears(field);
    }
  }

  /** The drawer may be on another session than it is to be: the selected one is listed as `selected`, if it is. */
  private strays(selected: Row | undefined, wide: boolean): void {
    if (this.goes) {
      // Where it goes it looks again.
      return;
    }
    if (this.follows && wide) {
      this.follow(selected);
    } else if (this.gone) {
      this.leaves();
    }
  }

  private follow(selected: Row | undefined): void {
    if (this.selected === null) {
      this.leaves();
    } else if (selected && this.selected !== this.session) {
      this.leaves({ row: selected, follows: true });
    }
  }

  /** Every draft is saved, and then the drawer goes to `goal`, or away. Whether it will: not with a draft that cannot be saved now. */
  leaves(goal = AWAY): boolean {
    const drafts = TYPED.filter((field) => this.changed(field));
    if (drafts.length > 0 && !this.sends()) {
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
    this.session = row?.session;
    this.row = row;
    this.gone = false;
    this.bar = undefined;
    this.follows = follows;
    this.goal = undefined;
    this.stored = texts(row);
    this.heard = texts(row);
    this.colouring.starts(row?.colour ?? null);
    this.drafts = {};
    this.wrong.clear();
    this.unsaved.clear();
    this.warned = false;
  }
}
