// Draws the panels that are open, and hears what every panel has: its tabs,
// the ways to close it and the keys that are the panel's (modal.ts). A panel
// covers the session and is modal: nothing of the page beside it can be
// pressed or has the keyboard. In the phone layout it is a sheet at the
// bottom of the page. In the wide layout the sessions list is docked to the
// page's left edge, Settings to its right one, and any other panel is a
// dialog in its middle. The stylesheets make that difference (panels.css and
// phone.css), so a panel that is open stays the same one when the layout
// changes.
//
// Which panel is open is decided in layout.ts and panels.ts. To add a panel
// as a tab, name it in `SHEETS` and here, and give the document its tab
// `tab-<panel>` and its part `pane-<panel>`. A panel of another sheet, such
// as a confirmation or the pairing of another browser, has a dialog of its
// own in the document, after the others, and is named in `ALL` and in
// `DIALOGS`; a button of it with the class `close` closes it, its Cancel
// calls `Around.close`, and `FIRST` names what gets the keyboard as it opens.
// What a panel holds is its own file's, as the sessions list is
// large-list.ts's, the palette palette-panel.ts's, the composer
// compose-panel.ts's, the key bindings and their confirmation
// keys-panel.ts's, the copy panel copy-panel.ts's, the confirmation of a
// Delete delete-panel.ts's and the pairing's dialog pair-dialog.ts's. The
// annotations drawer is a panel only in the phone layout: annotations-drawer.ts
// makes it a dialog there.
import { Held, asks, beyond, layers } from "./modal";
import { type Panel, SHEETS, turned } from "./panels";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The titles of the panels whose sheet has none of its own: the wide layout shows them in place of the tabs. */
const TITLES: Partial<Record<Panel, string>> = { sessions: "Sessions", commands: "Commands", keys: "Keys" };

/** The dialog of the document that each panel is shown in. */
const DIALOGS: Record<Panel, string> = {
  sessions: "list",
  commands: "list",
  keys: "list",
  "this-browser": "settings-panel",
  notifications: "settings-panel",
  "key-row": "settings-panel",
  "paired-browsers": "settings-panel",
  passkeys: "settings-panel",
  compose: "compose-panel",
  copy: "copy-panel",
  annotations: "annotations-drawer",
  delete: "delete-panel",
  rebind: "rebind-panel",
  pair: "pair-panel",
};

/**
 * What gets the keyboard as a panel without a tab opens: its Cancel. The
 * composer gives it to its field, and so has the on-screen keyboard of a
 * touch device while it is open (resolution #1139, item 29). The copy panel
 * gives it to its text, which cannot be typed into: on a touch device it is
 * `readonly` and brings up none.
 */
const FIRST: Partial<Record<Panel, string>> = {
  compose: "compose-text",
  copy: "copy-text",
  delete: "delete-cancel",
  rebind: "rebind-cancel",
  pair: "pair-cancel",
};

/** What has the keyboard as a panel with a field opens: that, or what takes no text where the field would bring up an on-screen keyboard. */
const FIELDS: Partial<Record<Panel, { field: string; rest: string }>> = {
  sessions: { field: "search", rest: "list-rows" },
  commands: { field: "palette-search", rest: "palette-rows" },
  keys: { field: "keys-search", rest: "keys-rows" },
  annotations: { field: "annotations-name", rest: "close-annotations" },
};

/** The buttons of the page that open a panel. */
const WAYS: Partial<Record<Panel, readonly string[]>> = {
  sessions: ["open-list", "strip-sessions", "key-sessions"],
  commands: ["commands"],
  keys: ["keys"],
  "this-browser": ["settings", "key-settings"],
  compose: ["compose", "key-compose"],
  copy: ["copy", "key-copy"],
};

/** Has `opens` hear of each button that opens a panel. */
export function hearsWays(opens: (panel: Panel) => void, signal: AbortSignal): void {
  for (const [panel, ways] of Object.entries(WAYS)) {
    for (const way of ways) {
      element(way).addEventListener("click", () => opens(panel as Panel), { signal });
    }
  }
}

/** What may have the keyboard, of which some cannot be reached with Tab. */
const CONTROLS = "a[href], button, input, select, textarea, [tabindex]";

/** What a panel asks of the view. */
export type Around = {
  /** What the keys are for: the sheet that is on top, or the part of the page beside the session that has them. */
  held(): unknown;
  /** The user chose the tab of `panel`. */
  tab(panel: Panel): void;
  /** The user closes the top panel. */
  close(): void;
};

/** The controls that Tab reaches while `dialog` is on top, in their order: its own, and those of the lost-connection bar that lies over it. */
function stops(dialog: HTMLElement): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>(CONTROLS)].filter(
    (one) =>
      (dialog.contains(one) || element("lost").contains(one)) &&
      one.tabIndex >= 0 &&
      !one.matches(":disabled") &&
      one.getClientRects().length > 0,
  );
}

export class Sheet {
  private readonly held = new Held();
  /** The dialog on top, if one is open. */
  private top: HTMLElement | undefined;

  constructor(around: Around, signal: AbortSignal) {
    for (const tabs of SHEETS) {
      for (const panel of tabs) {
        this.hears(tabs, panel, around, signal);
      }
    }
    for (const button of document.querySelectorAll("#view > [role=dialog] .close")) {
      button.addEventListener("click", () => around.close(), { signal });
    }
    // A tap outside. What is under the scrim hears nothing of it.
    element("scrim").addEventListener("click", () => around.close(), { signal });
    // Before anything else of the page hears of the key.
    document.addEventListener(
      "keydown",
      (event) => {
        if (!this.held.goes(event, around.held())) {
          event.preventDefault();
          event.stopImmediatePropagation();
        }
      },
      { capture: true, signal },
    );
    // After the panel itself: a part of it may take a key for its own. The
    // keyboard may be nowhere, as when what had it is gone.
    document.addEventListener("keydown", (event) => this.key(event, around), { signal });
  }

  /** Has the tab of `panel` heard, which is one of `tabs`. */
  private hears(tabs: readonly Panel[], panel: Panel, around: Around, signal: AbortSignal): void {
    const tab = element(`tab-${panel}`);
    tab.addEventListener("click", () => around.tab(panel), { signal });
    tab.addEventListener(
      "keydown",
      (event) => {
        const { ctrlKey, altKey, metaKey, shiftKey, key } = event;
        const to = turned(tabs, panel, key);
        if (to && !(ctrlKey || altKey || metaKey || shiftKey)) {
          event.preventDefault();
          around.tab(to);
        }
      },
      { signal },
    );
  }

  /** Does what `event` asks of the panel on top. */
  private key(event: KeyboardEvent, around: Around): void {
    const asked = asks(event);
    if (!this.top || !asked) {
      return;
    }
    event.preventDefault();
    if (asked === "close") {
      around.close();
    } else {
      const at = document.activeElement ?? document.body;
      (beyond<Element>(stops(this.top), at, asked === "previous") as HTMLElement | undefined)?.focus();
    }
  }

  /** Shows the panels that are `open`, the last on top, the one of a sheet with no title of its own by the sheet's `tabs` or by its own title. */
  draw(open: readonly Panel[], tabs: boolean): void {
    const dialogs = open.map((panel) => element(DIALOGS[panel]));
    this.top = dialogs.at(-1);
    element("scrim").hidden = !this.top;
    // What the page says of what the user just did is said under a panel
    // too, and a toast and the lost-connection bar lie over every panel.
    layers(
      document.querySelectorAll<HTMLElement>("#view > :not([role=status], [role=alert], #scrim, #toast)"),
      document.querySelectorAll<HTMLElement>("#view > [role=dialog]"),
      dialogs,
    );
    element("list").classList.toggle("docked", open.includes("sessions"));
    element("list-title").textContent = open.map((panel) => TITLES[panel] ?? "").join("");
    element("list-title").hidden = tabs;
    element("tabs").hidden = !tabs;
    for (const panel of SHEETS.flat()) {
      this.pane(panel, open.includes(panel), tabs || !TITLES[panel]);
    }
  }

  /** Shows what `panel` holds if it is `open`, as that of a tab where its sheet shows `tabs`. */
  private pane(panel: Panel, open: boolean, tabs: boolean): void {
    const [tab, pane] = [element(`tab-${panel}`), element(`pane-${panel}`)];
    tab.setAttribute("aria-selected", `${open}`);
    tab.tabIndex = open ? 0 : -1;
    pane.hidden = !open;
    if (tabs) {
      pane.setAttribute("role", "tabpanel");
      pane.setAttribute("aria-labelledby", tab.id);
    } else {
      pane.removeAttribute("role");
      pane.removeAttribute("aria-labelledby");
    }
  }

  /**
   * Gives `panel`, which has just opened, the keyboard: its field, unless
   * that would bring up an on-screen keyboard on a `touch` device.
   */
  enter(panel: Panel, touch: boolean): void {
    const fields = FIELDS[panel];
    const first = fields ? fields[touch ? "rest" : "field"] : FIRST[panel];
    if (first) {
      element(first).focus();
    } else {
      this.keeps(panel);
    }
  }

  /** Has all of the tab of `panel` in sight, where not all tabs of its sheet are. */
  sees(panel: Panel): void {
    document.getElementById(`tab-${panel}`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }

  /** Gives the tab of `panel` the keyboard, and has all of it in sight, or the close button where there are no tabs. */
  keeps(panel: Panel): void {
    const tab = element(`tab-${panel}`);
    const close = element(DIALOGS[panel]).querySelector(".close") as HTMLElement;
    (tab.getClientRects().length > 0 ? tab : close).focus();
    this.sees(panel);
  }
}
