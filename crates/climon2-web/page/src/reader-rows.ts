// What Screen reader mode gives a screen reader of the session (WACC-06;
// resolution #1141, items 6 to 11): the text of each row in sight, and in
// the description of the session's field the ways to read the session and to
// leave it. How they stand on the page is screen-reader.ts's.
//
// The rows are read from the terminal's own picture, and never spoken by
// themselves: a user moves through them. A program may redraw its screen
// without end, so they are given once a second at most, and what is read then
// is the screen and no more. With the mode off nothing listens and nothing
// is read.
//
// xterm.js has a screen reader mode of its own, which stays off. It writes
// all new output into a region that is spoken and has no bound while no line
// ends, and it changes how keys are read.
import type { IBufferLine, IDisposable, Terminal } from "@xterm/xterm";
import { type Bound, first } from "./commands";
import type { Preferences } from "./messages";
import type { Known } from "./vacant";

/** How long rows that were given stay as they are, in ms. */
export const PACE = 1000;

/** What a row with nothing on it says: a row without any text would be passed over. */
export const BLANK = "\u00a0";

/** The text of each row of `terminal` that is in sight, in order, without the blanks at its end. */
function inSight({ rows, buffer }: Pick<Terminal, "rows" | "buffer">): string[] {
  const { active } = buffer;
  return Array.from({ length: rows }, (_, at) => (active.getLine(active.viewportY + at) as IBufferLine).translateToString().trimEnd() || BLANK);
}

export class ReaderRows {
  /** What ends listening to the terminal, while the mode is on. */
  private heard: IDisposable | undefined;
  /** Runs while the rows that were given last stay. */
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** Whether the terminal drew anything since they were given. */
  private late: boolean | undefined;

  /** `gives` is given the rows anew, and none when the mode is turned off. */
  constructor(
    private readonly terminal: Pick<Terminal, "rows" | "buffer" | "onRender">,
    private readonly gives: (rows: readonly string[]) => void,
  ) {}

  /** Has the rows given from now on, or no more. */
  turns(on: boolean): void {
    const { heard } = this;
    if (on && !heard) {
      this.heard = this.terminal.onRender(() => this.drew());
      this.reads();
    } else if (!on && heard) {
      heard.dispose();
      this.heard = undefined;
      clearTimeout(this.timer);
      this.timer = undefined;
      this.gives([]);
    }
  }

  /** The terminal drew something. */
  private drew(): void {
    if (this.timer === undefined) {
      this.reads();
    } else {
      this.late = true;
    }
  }

  private reads(): void {
    this.late = false;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      if (this.late) {
        this.reads();
      }
    }, PACE);
    this.gives(inSight(this.terminal));
  }
}

/** What the web view draws of a session itself. All else stands in its place. */
const PICTURES = ["live", "history"];

/** Whether the rows are to be given: the mode is on, and a picture of a session is in sight. */
export function listed(now: Pick<Preferences, "screen_reader_mode">, { selection, small }: Pick<Known, "selection" | "small">): boolean {
  return now.screen_reader_mode && !small && PICTURES.includes(String(selection?.view));
}

/**
 * What the session's field says of itself: how to read the session, how to
 * turn the mode on or off, and how to leave, by the keys actually bound.
 * Nothing before they are known.
 */
export function ways(bindings: Bound | undefined, now: Pick<Preferences, "key_mode" | "screen_reader_mode">): string {
  if (!bindings) {
    return "";
  }
  const key = (id: string) => first(id, bindings, now.key_mode);
  const leaves = key("focus.next");
  return [
    `${key("palette") ?? "Commands, outside the session,"} opens the commands.`,
    "Select and copy, there, gives the session as text to read.",
    `Toggle screen reader mode, there too, turns ${now.screen_reader_mode ? "off" : "on"} the list of the rows on the screen.`,
    ...(leaves === undefined ? [] : [`${leaves} leaves the session.`]),
  ].join(" ");
}
