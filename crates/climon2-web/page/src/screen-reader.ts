// Draws what a screen reader is given of the session (WACC-06; resolution
// #1141, items 6 to 11): the list of the rows in sight, over them and seen by
// nobody, the description of the session's field, and the switch of Screen
// reader mode in Settings. What each says, and when, is reader-rows.ts's.
//
// The list is no live region, and is on the page only while the mode is on.
// Nothing of xterm.js's own but its field is there for a screen reader: it
// hides the rows that it draws, and its own screen reader mode stays off.
import type { Terminal } from "@xterm/xterm";
import type { Told } from "./around";
import type { Choices } from "./choices";
import { ReaderRows, listed, ways } from "./reader-rows";
import { plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

export class ScreenReader {
  private readonly heard = new AbortController();
  private readonly list = document.createElement("ul");
  private readonly rows: ReaderRows;

  /** `terminal` is, or will be, on the page. `turns` is called when the user turns the mode on or off by its switch. */
  constructor(
    private readonly terminal: Terminal,
    turns: (on: boolean) => void,
  ) {
    this.list.id = "reader-rows";
    // WebKit takes a list with no marks for none, unless it says so.
    this.list.setAttribute("role", "list");
    this.list.setAttribute("aria-label", "Rows on the screen");
    this.rows = new ReaderRows(terminal, (rows) => this.shows(rows));
    const part = element("screen-reader");
    part.addEventListener("click", () => turns(part.getAttribute("aria-checked") !== "true"), { signal: this.heard.signal });
  }

  /** Draws it all for the preferences as they hold `now` and what the web monitor `told`. */
  draw(now: Choices["now"], told: Pick<Told, "bindings" | "selection" | "small">): void {
    element("screen-reader").setAttribute("aria-checked", String(now.screen_reader_mode));
    element("terminal-ways").textContent = ways(told.bindings, now);
    this.rows.turns(listed(now, told));
  }

  /** Shows `rows`. One whose text is the same is left as it is. */
  private shows(rows: readonly string[]): void {
    const { list, terminal } = this;
    // Over the rows as they are drawn, once the terminal is open.
    const screen = terminal.element?.querySelector(".xterm-screen");
    if (rows.length === 0) {
      list.remove();
    } else if (screen && !list.isConnected) {
      screen.append(list);
    }
    while (list.children.length > rows.length) {
      list.lastElementChild?.remove();
    }
    rows.forEach((text, at) => {
      const row = list.children[at] ?? list.appendChild(document.createElement("li"));
      if (row.textContent !== text) {
        plain(row, "reader-row", text);
      }
    });
  }

  /** Leaves nothing on the page, and hears nothing more. */
  close(): void {
    this.heard.abort();
    this.rows.turns(false);
    element("terminal-ways").textContent = "";
  }
}
