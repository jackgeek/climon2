// What the editor of the key row does (WUI-12; resolution #1139, items 48 to
// 52): the user picks a key and then the place where it goes, or drags it, or
// uses the buttons. Each change is a whole new row, which is saved at once.
// What it looks like is row-editor.ts's.

/** The buttons that can move and never leave the row. The web monitor refuses a row without them. */
const SESSIONS = "sessions.large";
const SETTINGS = "web.settings";
const FIXED = [SESSIONS, SETTINGS];

// The two lists are those of climon2-core's `web_preferences`:
// key-row-names.json, which its test generates, holds these to them.

/** The key row of a user who has not changed it. */
export const DEFAULT_ROW: readonly string[] = [
  ...[SESSIONS, "Esc", "Tab", "Ctrl", "Alt", "Shift", "Left", "Down", "Up", "Right"],
  ...["PageUp", "PageDown", "Home", "End", "Delete", "prefix"],
  ...["web.compose", "web.copy", "web.font_smaller", "web.font_larger"],
  ...["web.full_screen", SETTINGS],
];

/** The names a row may hold besides those of the default one. */
export const OUTSIDE: readonly string[] = [
  ...["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"],
  ...["|", "/", "-", "~", ":"],
];

/** How far a pointer goes before it drags, in CSS pixels: a tap may slip by less. */
export const SLIP = 8;

/** Where a pointer holds a key: at a name of the row, elsewhere in the row, or among the keys that are not in it. */
export type Over = { key: string } | "row" | "spare";

/** What the user can do now with the buttons. */
export type Can = { left: boolean; right: boolean; turn: boolean; reset: boolean };

const same = (one: readonly string[], other: readonly string[]) => one.join() === other.join();

/** `row` without `name`. */
const without = (row: readonly string[], name: string) => row.filter((one) => one !== name);

/** `row` with `name` at the place `at`, wherever it was. */
const placed = (row: readonly string[], name: string, at: number) => without(row, name).toSpliced(at, 0, name);

/** `row` with `name`, which it lacks, at its end: before Settings where that is the last. */
const added = (row: readonly string[], name: string) =>
  placed(row, name, row.at(-1) === SETTINGS ? row.length - 1 : row.length);

/** `row`, which was `saved`, with the dragged key `name` held `over` a place. One that cannot leave is where it was. */
function held(saved: readonly string[], row: readonly string[], name: string, over: Over): readonly string[] {
  if (over === "spare") {
    return FIXED.includes(name) ? saved : without(row, name);
  }
  if (over !== "row") {
    return placed(row, name, row.indexOf(over.key));
  }
  return row.includes(name) ? row : added(row, name);
}

export class RowEditing {
  /** The row that is saved. */
  private saved: readonly string[] = [];
  /** The key that is picked. */
  private pick: string | undefined;
  /** The key under the pointer that is down, where that went down, and once it drags the key, the row with the key where it is held. */
  private touched: { pointer: number; name: string; x: number; y: number; row?: readonly string[] } | undefined;
  /** Whether the pointer that is down, or was last, dragged. */
  private slipped = false;
  private line = "";

  constructor(
    /** What the user calls the key or button of a name. */
    private readonly called: (name: string) => string,
    /** Saves a row in place of the one before. */
    private readonly save: (row: string[]) => void,
  ) {}

  /** The keys of the row in their order, a dragged one where it is held. */
  get row(): readonly string[] {
    return this.touched?.row ?? this.saved;
  }

  /** The keys that are not in the row. */
  get spare(): string[] {
    return [...OUTSIDE, ...DEFAULT_ROW].filter((name) => !this.row.includes(name));
  }

  get picked(): string | undefined {
    return this.pick;
  }

  /** The key that is dragged. */
  get dragged(): string | undefined {
    return this.touched?.row && this.touched.name;
  }

  /** What was done last, in words. */
  get says(): string {
    return this.line;
  }

  /** Whether the picked key is to be added to the row, and not to be taken out of it. */
  get adds(): boolean {
    return this.pick !== undefined && !this.saved.includes(this.pick);
  }

  get can(): Can {
    const at = this.at;
    return {
      left: at > 0,
      right: at >= 0 && at < this.saved.length - 1,
      turn: this.pick !== undefined && !FIXED.includes(this.pick),
      reset: !same(this.saved, DEFAULT_ROW),
    };
  }

  /** The row is `row` now. If that was done elsewhere, what is dragged falls back, and what was said is true no longer. */
  told(row: readonly string[]): void {
    if (!same(row, this.saved)) {
      this.saved = row;
      this.line = "";
      this.falls();
    }
  }

  /** The editor is not shown any more. */
  leaves(): void {
    this.picks(undefined);
    this.falls();
  }

  /**
   * The user pressed the key `name`, with a pointer or not: it is picked, or
   * the picked one takes its place in the row. The click that ends a drag is
   * none.
   */
  taps(name: string, pointer: boolean): void {
    if (!(pointer && this.slipped)) {
      this.pressed(name);
    }
  }

  private pressed(name: string): void {
    const { pick } = this;
    if (pick === name) {
      this.picks(undefined);
    } else if (pick !== undefined && this.saved.includes(name)) {
      this.pick = undefined;
      this.changes(placed(this.saved, pick, this.saved.indexOf(name)), pick);
    } else {
      this.picks(name);
    }
  }

  /** Moves the picked key one place that `way`. */
  moves(way: "left" | "right"): void {
    if (this.can[way]) {
      const pick = this.pick as string;
      this.changes(placed(this.saved, pick, this.at + (way === "left" ? -1 : 1)), pick);
    }
  }

  /** Takes the picked key out of the row, or adds it. One that was added stays picked, to be moved. */
  turns(): void {
    if (!this.can.turn) {
      return;
    }
    const pick = this.pick as string;
    if (this.adds) {
      this.changes(added(this.saved, pick), pick);
    } else {
      this.pick = undefined;
      this.changes(without(this.saved, pick), pick);
    }
  }

  /** Brings the default row back. */
  resets(): void {
    if (this.can.reset) {
      this.pick = undefined;
      this.puts(DEFAULT_ROW, "The key row is the default one.");
    }
  }

  /** `pointer` went down on the key `name`. */
  touches(pointer: number, name: string, x: number, y: number): void {
    this.slipped = false;
    this.touched = { pointer, name, x, y };
  }

  /** `pointer` is at a place now. Whether it drags a key. */
  drags(pointer: number, x: number, y: number): boolean {
    const { touched } = this;
    if (touched?.pointer !== pointer) {
      return false;
    }
    if (!touched.row && Math.hypot(x - touched.x, y - touched.y) >= SLIP) {
      touched.row = this.saved;
      this.slipped = true;
      this.picks(undefined);
    }
    return touched.row !== undefined;
  }

  /** The dragged key is held `over` a place: there it goes. Settings and Sessions stay in the row. */
  holds(over: Over): void {
    const { touched } = this;
    if (touched?.row) {
      touched.row = held(this.saved, touched.row, touched.name, over);
    }
  }

  /** `pointer` was lifted: the dragged key stays where it was held. */
  lifts(pointer: number): void {
    const { touched, row } = this;
    if (touched?.pointer !== pointer) {
      return;
    }
    this.falls();
    if (!same(row, this.saved)) {
      this.changes(row, touched.name);
    }
  }

  /** The browser took `pointer` for something of its own. */
  cancels(pointer: number): void {
    if (this.touched?.pointer === pointer) {
      this.falls();
    }
  }

  /** Has `name` picked, or none. */
  private picks(name: string | undefined): void {
    this.pick = name;
    this.line = name === undefined ? "" : `${this.called(name)} is picked. ${this.stands(name)}`;
  }

  /** Where the picked key is in the row, or -1, also where none is picked. */
  private get at(): number {
    return this.saved.indexOf(this.pick as string);
  }

  /** What is dragged goes back to where it was. */
  private falls(): void {
    this.touched = undefined;
  }

  /** Where the key `name` is, in words. */
  private stands(name: string): string {
    const at = this.saved.indexOf(name);
    if (at < 0) {
      return "It is not in the row.";
    }
    const stays = FIXED.includes(name) ? ", and can move but not leave" : "";
    return `It is ${at + 1} of ${this.saved.length} in the row${stays}.`;
  }

  /** The row is `row` from now on, in which `name` has a new place or none. */
  private changes(row: readonly string[], name: string): void {
    const at = row.indexOf(name);
    this.puts(row, `${this.called(name)} is ${at < 0 ? "out of" : `${at + 1} of ${row.length} in`} the row.`);
  }

  private puts(row: readonly string[], line: string): void {
    this.falls();
    this.saved = row;
    this.line = line;
    this.save([...row]);
  }
}
