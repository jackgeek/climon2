// Draws the wide layout and hears what the user does with it: the sidebar,
// the header, and the ways back to what is closed or hidden. The large
// sessions list draws itself (large-list.ts). What each does to the layout is decided in layout.ts, and what
// the header says in header.ts.
import { step, stepped } from "./browsing";
import type { Choices } from "./choices";
import { header } from "./header";
import { command } from "./keys";
import { type Layout, type Place, STEP } from "./layout";
import { LargeList, inSight } from "./large-list";
import { draw, enter } from "./list";
import type { Report, Row, Selection } from "./messages";
import { lines } from "./rows";
import { TakeControl } from "./take";
import { tooLarge } from "./too-large";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the view asks of the rest of the page. */
export type Page = {
  /** The user chose `session`. */
  choose(session: string): void;
  /** The user asked for control of `session` on its take control screen: the request's number. */
  take(session: string): number;
  /** Gives the session the keyboard. */
  focus(): void;
  /** What covers the session, or where the keyboard is, may have changed. */
  presents(): void;
  /** The user holds an edge that changes the session's room, or let go of it. */
  holds(held: boolean): void;
};

/** The parts of the view that the large list covers. */
const COVERED = ["sidebar", "show-drawers", "header", "terminal", "take-control", "too-large"];

/** What the web monitor told that the view shows. */
export type Told = {
  /** The sessions in the monitor's order, once it has listed them. */
  rows: Row[] | undefined;
  selection: Selection | undefined;
  /** Whether the user is scrolled back in the session's history. */
  back: boolean;
  /** Why the monitor's latest look for sessions was incomplete, if it was. */
  incomplete: string | null;
};

export class View {
  private readonly heard = new AbortController();
  private readonly take: TakeControl;
  private readonly list = new LargeList(
    { choose: (session) => this.chosen(session), close: () => this.moved(this.layout.closeList()) },
    this.heard.signal,
  );

  constructor(
    private readonly layout: Layout,
    private readonly choices: Choices,
    private readonly page: Page,
    private told: Readonly<Told>,
  ) {
    this.take = new TakeControl((session) => page.take(session));
    this.hears();
    this.draw();
  }

  /**
   * Take control of the session whose take control screen is shown, as its
   * button does. Anywhere else it does nothing.
   */
  takeControl(): void {
    this.take.press(this.told.selection);
    this.draw();
  }

  /** The web monitor answered the request `request`: Take control can be pressed again. */
  answered(request: number): void {
    this.take.answered(request);
    this.draw();
  }

  /** How much of the session shows, when the page has room for one. */
  get presence(): Report["presence"] {
    if (this.layout.list) {
      return "covered";
    }
    return this.within() ? "glanced" : "viewed";
  }

  /** Discards what it holds of the user's sessions, and hears nothing more. */
  close(): void {
    this.heard.abort();
    this.layout.closeList();
    this.told = { rows: undefined, selection: undefined, back: false, incomplete: null };
    this.draw();
    element("view").hidden = true;
  }

  private get rows(): Row[] {
    return this.told.rows ?? [];
  }

  /** Whether the keyboard is in the sidebar. */
  private within(): boolean {
    return element("sidebar").contains(document.activeElement);
  }

  /** Draws everything as it is now. */
  draw(): void {
    const { layout } = this;
    const { hidden, sidebar, list } = layout;
    const collapsed = sidebar === "collapsed";
    element("view").hidden = false;
    element("sidebar").hidden = hidden || sidebar === "closed";
    element("sessions").hidden = !this.told.rows;
    element("sidebar").classList.toggle("collapsed", collapsed);
    element("sidebar").style.width = collapsed ? "53px" : `${layout.width(innerWidth)}px`;
    const swap = collapsed ? "Expand sessions" : "Collapse sessions";
    element("collapse").title = swap;
    element("collapse").setAttribute("aria-label", swap);
    element("header").hidden = hidden;
    element("show-sessions").hidden = sidebar !== "closed";
    element("show-drawers").hidden = !hidden;
    element("list").hidden = !list;
    for (const covered of COVERED) {
      element(covered).inert = list;
    }
    const { selection, back, incomplete } = this.told;
    const selected = selection?.session ?? null;
    draw(element("sessions"), this.rows, {
      selected,
      choose: (session) => this.chosen(session),
      lines,
      refuge: element("sessions"),
    });
    if (list) {
      this.list.told(this.rows, selected);
    } else {
      this.list.close();
    }
    const items = header({
      row: this.rows.find((row) => row.session === selected),
      selection,
      back,
      mode: this.choices.now.key_mode,
      incomplete,
    });
    for (const [item, text] of Object.entries(items)) {
      element(item).textContent = text;
    }
    const screen = this.take.screen(selection);
    element("take-control").hidden = !screen;
    element("take-control-says").textContent = screen?.says ?? "";
    (element("take-control-button") as HTMLButtonElement).disabled = !screen?.armed;
    const refused = tooLarge(selection);
    element("too-large").hidden = !refused;
    element("too-large-says").textContent = refused?.says ?? "";
  }

  private chosen(session: string): void {
    this.layout.closeList();
    this.page.choose(session);
    this.moved("session");
  }

  /** The layout changed, and the keyboard goes to `place`, if it moves. */
  private moved(place?: Place): void {
    this.draw();
    if (place === "session") {
      this.page.focus();
    } else if (place === "sidebar") {
      this.enter();
    }
    this.page.presents();
  }

  /** Moves the keyboard to the selected row of the sidebar, or to what else it has. */
  private enter(): void {
    const sidebar = element("sidebar");
    const at =
      sidebar.querySelector('[aria-current="true"]') ??
      sidebar.querySelector("li button") ??
      sidebar.querySelector("button");
    (at as HTMLElement).focus();
  }

  /** Has the sidebar's drag and `+` and `-` keys, its commands and buttons heard. */
  private hears(): void {
    const { layout } = this;
    const { signal } = this.heard;
    const commands = {
      "sessions.focus": () => this.moved(layout.sessions(this.within())),
      "sessions.large": () => this.opensList(),
      "drawers.toggle": () => this.moved(layout.drawers()),
    };
    document.addEventListener(
      "keydown",
      (event) => {
        const run = command(event, this.choices.now.key_mode);
        if (run) {
          // Neither the session nor the browser gets the key of a command.
          event.preventDefault();
          event.stopPropagation();
          if (!event.repeat) {
            commands[run]();
          }
        }
      },
      { capture: true, signal },
    );
    // A click on a button leaves the keyboard where it is.
    element("view").addEventListener(
      "mousedown",
      (event) => {
        if ((event.target as Element).closest("button")) {
          event.preventDefault();
        }
      },
      { signal },
    );
    // A button pressed by the keyboard has it, and may be gone afterwards.
    // The browser counts no click then.
    const pressed = (id: string, run: () => Place | undefined) =>
      element(id).addEventListener(
        "click",
        ({ detail }) => {
          const place = run();
          this.moved(detail === 0 ? place : undefined);
        },
        { signal },
      );
    pressed("collapse", () => {
      layout.collapse();
      return undefined;
    });
    pressed("show-sessions", () => layout.sessions(false));
    // The keyboard that pressed it is the session's once it is shown.
    pressed("take-control-button", () => {
      this.take.press(this.told.selection);
      return "session";
    });
    pressed("show-drawers", () => layout.drawers());
    element("open-list").addEventListener("click", () => this.opensList(), { signal });
    element("close-list").addEventListener("click", () => this.moved(layout.closeList()), { signal });
    element("sidebar").addEventListener("keydown", (event) => this.sidebarKey(event), { signal });
    window.addEventListener("resize", () => this.draw(), { signal });
    this.hearsEdge(signal);
  }

  private opensList(): void {
    if (!this.layout.list) {
      this.layout.openList(this.within() ? "sidebar" : "session");
      this.draw();
      this.list.open(this.rows, this.told.selection?.session ?? null);
      this.page.presents();
    }
  }

  private sidebarKey(event: KeyboardEvent): void {
    const { key, ctrlKey, metaKey } = event;
    const sessions = element("sessions");
    const by = step(event, inSight(sessions), true);
    if (ctrlKey || metaKey) {
      // The browser's own, such as its zoom.
    } else if (key === "Escape") {
      this.moved("session");
    } else if (key === "+" || key === "-") {
      this.layout.widen(key === "+" ? STEP : -STEP, innerWidth);
      this.draw();
    } else if (key === "/") {
      // It opens the search and is not typed into it.
      event.preventDefault();
      this.opensList();
    } else if (by !== undefined) {
      // The highlighted row is the one that has the keyboard.
      event.preventDefault();
      const at = (event.target as HTMLElement).dataset.session ?? null;
      enter(sessions, stepped(this.rows, at, by));
    }
  }

  /** The sidebar's edge can be dragged. */
  private hearsEdge(signal: AbortSignal): void {
    const { layout, page } = this;
    const edge = element("edge");
    const ends = (end: () => void) => (event: PointerEvent) => {
      if (edge.hasPointerCapture(event.pointerId)) {
        end();
        this.draw();
        page.holds(false);
      }
    };
    edge.addEventListener(
      "pointerdown",
      (event) => {
        if (event.button === 0) {
          event.preventDefault();
          edge.setPointerCapture(event.pointerId);
          page.holds(true);
        }
      },
      { signal },
    );
    edge.addEventListener(
      "pointermove",
      (event) => {
        if (edge.hasPointerCapture(event.pointerId)) {
          layout.drag(event.clientX, innerWidth);
          this.draw();
        }
      },
      { signal },
    );
    edge.addEventListener("pointerup", ends(() => layout.drop()), { signal });
    edge.addEventListener("pointercancel", ends(() => layout.cancel()), { signal });
  }
}
