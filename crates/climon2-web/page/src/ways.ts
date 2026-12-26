// The ways into a panel that are on the page all the while: the buttons of
// the sidebar, the header, the strip and the key row, the palette's hint,
// the label of the selected session, and the links slot and the strip's
// mark of the links, which open the links dialog. What each opens is the
// view's (view.ts). A Cancel that only closes its panel is heard here too.
import type { Panel } from "./panels";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What a way asks of the view. */
export type Ways = {
  /** Opens `panel`, unless a panel is open. */
  opens(panel: Panel): void;
  /** Opens the annotations of the selected session at its name. */
  annotates(): void;
  /** Opens the links dialog. */
  links(): void;
  /** Closes the top panel. */
  closes(): void;
};

/** The panel that each button opens, by the button's ID. */
const BUTTONS: Record<string, Panel> = {
  "open-list": "sessions",
  "strip-sessions": "sessions",
  "header-sessions": "sessions",
  commands: "commands",
  keys: "keys",
  settings: "this-browser",
  "key-settings": "this-browser",
  compose: "compose",
  "key-compose": "compose",
  copy: "copy",
  "key-copy": "copy",
};

/** What a press on a part of a row of items, or of the links slot, does. The first that the press is in counts. */
const PARTS: [string, (ways: Ways) => void][] = [
  [".palette_hint", (ways) => ways.opens("commands")],
  ["#header-items .label", (ways) => ways.annotates()],
  [".links, #links", (ways) => ways.links()],
];

/** Has every way heard, until `signal`. */
export function hearsWays(ways: Ways, signal: AbortSignal): void {
  for (const [id, panel] of Object.entries(BUTTONS)) {
    element(id).addEventListener("click", () => ways.opens(panel), { signal });
  }
  for (const row of ["header-items", "strip-items", "links"]) {
    element(row).addEventListener(
      "click",
      ({ target }) => PARTS.find(([part]) => (target as Element).closest(part))?.[1](ways),
      { signal },
    );
  }
  for (const cancel of ["pair-cancel", "rebind-cancel"]) {
    element(cancel).addEventListener("click", () => ways.closes(), { signal });
  }
}
