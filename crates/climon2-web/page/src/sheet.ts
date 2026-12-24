// Draws the panel that is open, and hears what every panel has: its tabs and
// the ways to close it. A panel covers the session and is modal: nothing of
// the page beside it can be pressed or has the keyboard. In the phone layout
// it is a sheet at the bottom of the page. In the wide layout it covers the
// page. The stylesheet makes that difference (phone.css), so a panel that is
// open stays the same one when the layout changes.
//
// Which panel is open is decided in layout.ts and panels.ts. To add a panel
// as a tab, name it in `SHEETS` and here, and give the document its tab
// `tab-<panel>` and its part `pane-<panel>`. What a panel holds is its own
// file's, as the sessions list is large-list.ts's.
import { type Panel, SHEETS, turned } from "./panels";
import { isTaken } from "./typing";

const element = (id: string) => document.getElementById(id) as HTMLElement;

const TITLES: Record<Panel, string> = { sessions: "Sessions", commands: "Commands", keys: "Keys" };

const [TABS] = SHEETS;

/** What a panel asks of the view. */
export type Around = {
  /** The user chose the tab of `panel`. */
  tab(panel: Panel): void;
  /** The user closes the top panel. */
  close(): void;
};

export class Sheet {
  private readonly sheet = element("list");

  constructor(around: Around, signal: AbortSignal) {
    for (const panel of TABS) {
      const tab = element(`tab-${panel}`);
      tab.addEventListener("click", () => around.tab(panel), { signal });
      tab.addEventListener(
        "keydown",
        (event) => {
          const { ctrlKey, altKey, metaKey, shiftKey, key } = event;
          const to = turned(TABS, panel, key);
          if (to && !(ctrlKey || altKey || metaKey || shiftKey)) {
            event.preventDefault();
            around.tab(to);
          }
        },
        { signal },
      );
    }
    element("close-list").addEventListener("click", () => around.close(), { signal });
    // A tap outside. What is under the scrim hears nothing of it.
    element("scrim").addEventListener("click", () => around.close(), { signal });
    this.sheet.addEventListener(
      "keydown",
      (event) => {
        if (event.key === "Escape" && !isTaken(event)) {
          around.close();
        }
      },
      { signal },
    );
  }

  /** Shows `panel`, or nothing, with the `tabs` of its sheet or its title alone. */
  draw(panel: Panel | undefined, tabs: boolean): void {
    const { sheet } = this;
    sheet.hidden = !panel;
    element("scrim").hidden = !panel;
    // What the page says of what the user just did is said under a panel too.
    for (const beside of document.querySelectorAll<HTMLElement>(
      "#view > :not([role=dialog], [role=status], #scrim)",
    )) {
      beside.inert = panel !== undefined;
    }
    element("list-title").textContent = panel ? TITLES[panel] : "";
    element("list-title").hidden = tabs;
    element("tabs").hidden = !tabs;
    for (const one of TABS) {
      const [tab, pane] = [element(`tab-${one}`), element(`pane-${one}`)];
      tab.setAttribute("aria-selected", `${one === panel}`);
      tab.tabIndex = one === panel ? 0 : -1;
      pane.hidden = one !== panel;
      if (tabs) {
        pane.setAttribute("role", "tabpanel");
        pane.setAttribute("aria-labelledby", tab.id);
      } else {
        pane.removeAttribute("role");
        pane.removeAttribute("aria-labelledby");
      }
    }
  }

  /**
   * Gives `panel`, which has just opened, the keyboard: its field, unless
   * that would bring up an on-screen keyboard on a `touch` device.
   */
  enter(panel: Panel, touch: boolean): void {
    if (panel !== "sessions") {
      this.keeps(panel);
    } else {
      element(touch ? "list-rows" : "search").focus();
    }
  }

  /** Gives the tab of `panel` the keyboard, or the close button where there are no tabs. */
  keeps(panel: Panel): void {
    element(element("tabs").hidden ? "close-list" : `tab-${panel}`).focus();
  }
}
