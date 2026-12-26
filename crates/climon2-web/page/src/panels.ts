// Which panels are open over the session, and in what order. A panel is a
// part of the page that opens over the session and covers it. Panels that
// share a sheet are its tabs: one takes the place of the other. A panel of
// another sheet lies over what is open, and only the one on top is used.
//
// What a panel looks like in each layout is sheet.ts's, and what is true of
// every open one modal.ts's.

/** The panels there are. */
export type Panel =
  | "sessions"
  | "commands"
  | "keys"
  | "this-browser"
  | "notifications"
  | "key-row"
  | "paired-browsers"
  | "passkeys"
  | "compose"
  | "copy"
  | "annotations"
  | "delete"
  | "rebind"
  | "links"
  | "forget"
  | "pair";

/** The panels of each sheet of tabs, in their order. The second is Settings. */
export const SHEETS: readonly (readonly Panel[])[] = [
  ["sessions", "commands", "keys"],
  ["this-browser", "notifications", "key-row", "paired-browsers", "passkeys"],
];

/** The panels of every sheet: those of tabs, and each that has a sheet of its own and no tab: the composer, the copy panel, the annotations sheet of the phone layout, the links dialog, each confirmation, and the pairing of another browser, which lies over all. */
export const ALL: readonly (readonly Panel[])[] = [...SHEETS, ["compose"], ["copy"], ["annotations"], ["delete"], ["rebind"], ["links"], ["forget"], ["pair"]];

/** An open sheet: the panel that it shows, what had the keyboard before it, and the sheet it lies over. */
type Open<Name, From> = { panel: Name; from: From; over: Open<Name, From> | undefined };

export class Panels<Name extends string, From> {
  private last: Open<Name, From> | undefined;

  constructor(private readonly sheets: readonly (readonly Name[])[]) {}

  /** The panel that is on top, if one is open. */
  get top(): Name | undefined {
    return this.last?.panel;
  }

  /** The sheet of the panel that is on top, if one is open. */
  get sheet(): readonly Name[] | undefined {
    return this.last && this.sheets[this.at(this.last.panel)];
  }

  /** The panel that each open sheet shows, from the lowest to the one on top. */
  get open(): Name[] {
    const panels: Name[] = [];
    for (let at = this.last; at; at = at.over) {
      panels.unshift(at.panel);
    }
    return panels;
  }

  /** Whether the sheet of `panel` is open, whichever of its panels it shows. */
  has(panel: Name): boolean {
    return this.open.some((one) => this.at(one) === this.at(panel));
  }

  /** Opens `panel`, with the keyboard at `from`. If its sheet is open, that shows it now and is on top. */
  show(panel: Name, from: From): void {
    const sheet = this.at(panel);
    let at = this.last;
    while (at && this.at(at.panel) !== sheet) {
      at = at.over;
    }
    this.last = at ? { ...at, panel } : { panel, from, over: this.last };
  }

  /** Closes the top sheet, and returns where the keyboard was before it. */
  close(): From | undefined {
    const closed = this.last;
    this.last = closed?.over;
    return closed?.from;
  }

  /** Closes the sheet that shows `panel`, wherever it lies. The others stay as they are. */
  drops(panel: Name): void {
    const without = (at: Open<Name, From> | undefined): Open<Name, From> | undefined =>
      at?.panel === panel ? at.over : at && { ...at, over: without(at.over) };
    this.last = without(this.last);
  }

  /** Which sheet `panel` is on. */
  private at(panel: Name): number {
    return this.sheets.findIndex((panels) => panels.includes(panel));
  }
}

/** Where each key goes in a row of `count` tabs from the one `at`. */
const TURNS = new Map<string, (at: number, count: number) => number>([
  ["ArrowLeft", (at, count) => (at + count - 1) % count],
  ["ArrowRight", (at, count) => (at + 1) % count],
  ["Home", () => 0],
  ["End", (_, count) => count - 1],
]);

/**
 * Makes room for what the user goes to: the annotations close, by `drawer`,
 * and every panel of `layout` but the dialog of a pairing, which stays over
 * all. Whether a panel closed. Each panel closes by the layout alone, so
 * this ends whatever a panel would wait for.
 */
export function cleared(layout: { readonly panel: string | undefined; close(): unknown }, drawer: { leaves(): void }): boolean {
  let closed = false;
  drawer.leaves();
  while (layout.panel && layout.panel !== "pair") {
    closed = true;
    layout.close();
  }
  return closed;
}

/** The tab of `tabs` to which `key` goes from `at`, if it is a key that does. */
export function turned<Name>(tabs: readonly Name[], at: Name, key: string): Name | undefined {
  const turn = TURNS.get(key);
  return turn && tabs[turn(tabs.indexOf(at), tabs.length)];
}
