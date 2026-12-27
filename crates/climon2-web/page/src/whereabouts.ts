// Where the keyboard is: in the session, to which every key goes then, or in
// the page around it (WACC-03 of the web monitor acceptance documents;
// resolution #1139, items 38 to 43). Around the session Tab and Shift+Tab go
// round every control, but never into the session, and Escape goes back to
// it. While a panel is open the keys are the panel's (sheet.ts). A control
// that has the keyboard is ringed by the stylesheets, and a line over the
// session says how to come back.
//
// Which area comes after which is areas.ts's, and what goes with the keyboard
// as it leaves the session and comes back is the view's.
import { type Area, around, crossed } from "./areas";
import type { Layout } from "./layout";
import { roves } from "./list";
import type { Selection } from "./messages";
import { asks, beyond } from "./modal";
import type { Place } from "./router";
import { stops } from "./stops";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The part of the document that each area is. */
const PARTS: Record<Area, string> = {
  sidebar: "sidebar",
  header: "header",
  annotations: "annotations-drawer",
  strip: "strip",
  keyRow: "key-row",
};

/** Whether the part `id` of the document holds what has the keyboard. */
const holds = (id: string) => element(id).contains(document.activeElement);

export class Whereabouts {
  private selection: Selection | undefined;

  /** `back` is called when the user goes back to the session. */
  constructor(
    private readonly layout: Pick<Layout, "panel" | "wide">,
    back: () => void,
    signal: AbortSignal,
  ) {
    // After the part that has the keyboard, which may take a key for its own.
    document.addEventListener("keydown", (event) => this.pressed(event, back), { signal });
    document.addEventListener("focusin", () => this.marks(), { signal });
    this.hearsPress(back, signal);
  }

  /** Has a press of the mouse or a finger heard, for where it leaves the keyboard. */
  private hearsPress(back: () => void, signal: AbortSignal): void {
    // A press on the session while the keyboard is beside it brings it back,
    // and is used up by that: the program hears nothing of it.
    document.addEventListener(
      "mousedown",
      (event) => {
        if (this.away && (event.target as Element).closest("#terminal")) {
          event.preventDefault();
          event.stopPropagation();
          back();
        }
      },
      { capture: true, signal },
    );
    // A click on a button leaves the keyboard where it is, and so does a
    // press on what is no control, such as the frame round the session: it
    // would leave the keyboard nowhere.
    element("view").addEventListener(
      "mousedown",
      (event) => {
        const target = event.target as Element;
        if (target.id === "terminal" || target.closest("button, .palette_hint, #sidebar, #header, #strip, #key-row, #lost, #scrim")) {
          event.preventDefault();
        }
      },
      { signal },
    );
  }

  /** Where the keyboard is, for the keys. The way back to the newest output lies in the session's place, and is a button like any other. A picture of the page (Snapshot mode) stands in the session's place. */
  get place(): Place {
    if (holds("picture") || (holds("terminal") && !document.activeElement?.closest("#history"))) {
      return "session";
    }
    if (this.sidebar) {
      return "sidebar";
    }
    return document.activeElement?.matches("textarea, input[type=text]") ? "text" : "elsewhere";
  }

  /** Whether the keyboard is in the sidebar. */
  get sidebar(): boolean {
    return holds("sidebar");
  }

  /** The area around the session that has the keyboard, if one has. */
  get area(): Area | undefined {
    return around(this.layout.wide).find((area) => holds(PARTS[area]));
  }

  /** Whether the user took the keyboard from the session to the page around it. In the key row it only rests, as on a touch device whose on-screen keyboard is down. */
  get away(): boolean {
    return holds("view") && !["terminal", "picture", "key-row"].some(holds);
  }

  /** Whether the keyboard is in an area whose keys the key row presses too, as it does the session's. */
  get roams(): boolean {
    return ["sidebar", "header", "strip"].includes(this.area as Area);
  }

  /** The area to which the keyboard goes `by` one, or none for the session. */
  crosses(by: 1 | -1): Area | undefined {
    const show = around(this.layout.wide).filter((area) => this.stops(area).length > 0);
    return crossed(show, this.area, by);
  }

  /** Gives the keyboard to the first control of `area`. */
  enters(area: Area): void {
    this.stops(area)[0].focus();
  }

  private stops(area: Area): HTMLElement[] {
    return stops((one) => element(PARTS[area]).contains(one));
  }

  /** The page shows `selection`, or none. */
  draw(selection: Selection | undefined): void {
    this.selection = selection;
    this.marks();
  }

  /** Marks where the keyboard is: over the session that it is not in it, and in the sidebar which row Tab goes to. */
  private marks(): void {
    const { selection, layout } = this;
    const drawn = selection?.view === "live" || selection?.view === "history";
    element("away").hidden = !(drawn && this.away && !layout.panel);
    roves(element("sessions"), selection?.session ?? null);
  }

  /** Does what `event` asks of the page around the session, unless a part of it did. */
  private pressed(event: KeyboardEvent, back: () => void): void {
    const asked = asks(event);
    if (!asked || event.defaultPrevented || this.layout.panel || this.place === "session") {
      return;
    }
    event.preventDefault();
    if (asked === "close") {
      back();
      return;
    }
    const all = stops((one) => element("view").contains(one) && (!element("terminal").contains(one) || one.closest("#history") !== null));
    (beyond<Element>(all, document.activeElement ?? document.body, asked === "previous") as HTMLElement | undefined)?.focus();
  }
}
