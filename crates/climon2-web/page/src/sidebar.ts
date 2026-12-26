// Hears what the user does in the sidebar: the keys that it has while the
// keyboard is in it, and the drag of its edge. Which rows it has is list.ts's
// to draw, and how wide it is layout.ts's to decide.
import { step, stepped } from "./browsing";
import { deletes } from "./delete";
import { type Dragged, hearsEdge } from "./edge";
import { inSight } from "./large-list";
import { type Layout, STEP } from "./layout";
import { enter } from "./list";
import type { Row } from "./messages";
import { hearsPlain } from "./plain-keys";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the sidebar asks of the view. */
export type Around = Pick<Dragged, "holds" | "draws"> & {
  rows(): Row[];
  /** The user searches the sessions. */
  searches(): void;
  /** The user asks to delete `session`. */
  remove(session: string): void;
};

/** Gives the keyboard to the selected row, or to what else the sidebar has. */
export function enters(): void {
  const sidebar = element("sidebar");
  const at =
    sidebar.querySelector('[aria-current="true"]') ??
    sidebar.querySelector("li button") ??
    sidebar.querySelector("button");
  (at as HTMLElement).focus();
}

function pressed(event: KeyboardEvent, layout: Layout, around: Around): void {
  const { key, ctrlKey, metaKey } = event;
  const sessions = element("sessions");
  const by = step(event, inSight(sessions), true);
  // The highlighted row is the one that has the keyboard.
  const at = (event.target as HTMLElement).dataset.session;
  if (ctrlKey || metaKey) {
    // The browser's own, such as its zoom.
  } else if (key === "+" || key === "-") {
    layout.widen(key === "+" ? STEP : -STEP, innerWidth);
    around.draws();
  } else if (key === "/") {
    // It opens the search and is not typed into it.
    event.preventDefault();
    around.searches();
  } else if (by !== undefined) {
    event.preventDefault();
    enter(sessions, stepped(around.rows(), at ?? null, by));
  } else if (deletes(event) && at !== undefined) {
    event.preventDefault();
    around.remove(at);
  }
}

/** Has the keys of the sidebar and the drag of its edge heard. */
export function hears(layout: Layout, around: Around, signal: AbortSignal): void {
  element("sidebar").addEventListener("keydown", (event) => pressed(event, layout, around), { signal });
  const { holds, draws } = around;
  const widens = (by: number) => () => {
    layout.widen(by, innerWidth);
    draws();
  };
  hearsPlain(element("edge"), { ArrowLeft: widens(-STEP), ArrowRight: widens(STEP) }, signal);
  const drags = ({ clientX }: PointerEvent) => layout.drag(clientX, innerWidth);
  hearsEdge(element("edge"), { drags, drops: () => layout.drop(), cancels: () => layout.cancel(), holds, draws }, signal);
}
