// Which panels are open over the session, and in what order. A panel is a
// part of the page that opens over the session and covers it. Panels that
// share a sheet are its tabs: one takes the place of the other. A panel of
// another sheet lies over what is open, and only the one on top is used.
//
// What a panel looks like in each layout, and what it covers, is sheet.ts's.
import type { Place } from "./layout";

/** The panels there are. */
export type Panel = "sessions" | "commands" | "keys";

/** The panels of each sheet, in the order of its tabs. */
export const SHEETS: readonly (readonly Panel[])[] = [["sessions", "commands", "keys"]];

export class Panels<Name extends string> {
  /** The open sheets, the top one last: the panel that each shows, and where the keyboard was before it. */
  private readonly open: { panel: Name; from: Place }[] = [];

  constructor(private readonly sheets: readonly (readonly Name[])[]) {}

  /** The panel that is on top, if one is open. */
  get top(): Name | undefined {
    return this.open[this.open.length - 1]?.panel;
  }

  /** Opens `panel`, with the keyboard in `from`. If its sheet is open, that shows it now and is on top. */
  show(panel: Name, from: Place): void {
    const sheet = this.sheets.find((panels) => panels.includes(panel));
    const at = this.open.findIndex((one) => sheet?.includes(one.panel));
    if (at < 0) {
      this.open.push({ panel, from });
    } else {
      this.open.length = at + 1;
      this.open[at].panel = panel;
    }
  }

  /** Closes the top sheet, and returns where the keyboard was before it. */
  close(): Place | undefined {
    return this.open.pop()?.from;
  }
}

/** Where each key goes in a row of `count` tabs from the one `at`. */
const TURNS = new Map<string, (at: number, count: number) => number>([
  ["ArrowLeft", (at, count) => (at + count - 1) % count],
  ["ArrowRight", (at, count) => (at + 1) % count],
  ["Home", () => 0],
  ["End", (_, count) => count - 1],
]);

/** The tab of `tabs` to which `key` goes from `at`, if it is a key that does. */
export function turned<Name>(tabs: readonly Name[], at: Name, key: string): Name | undefined {
  const turn = TURNS.get(key);
  return turn && tabs[turn(tabs.indexOf(at), tabs.length)];
}
