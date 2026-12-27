// Brings the drag of an edge, which changes the room that the session has, to
// what holds its place: the sidebar's edge (layout.ts) and that of the
// annotations drawer (drawer-height.ts).

/** What a drag of an edge does. */
export type Dragged = {
  /** The edge is where `event` is. */
  drags(event: PointerEvent): void;
  /** The user let go of it. */
  drops(): void;
  /** The drag was taken from the user. */
  cancels(): void;
  /** Whether the user holds it, and so changes the session's room. */
  holds(held: boolean): void;
  /** Has the page drawn as it is now. */
  draws(): void;
};

/** Says of `edge` how large what it bounds is `now`, and may be at `least` and at `most`, in CSS pixels. */
export function measures(edge: HTMLElement, least: number, now: number, most: number): void {
  edge.setAttribute("aria-valuemin", `${least}`);
  edge.setAttribute("aria-valuenow", `${now}`);
  edge.setAttribute("aria-valuemax", `${most}`);
}

/** Has the drag of `edge` heard. */
export function hearsEdge(edge: HTMLElement, { drags, drops, cancels, holds, draws }: Dragged, signal: AbortSignal): void {
  const ends = (end: () => void) => (event: PointerEvent) => {
    if (edge.hasPointerCapture(event.pointerId)) {
      end();
      draws();
      holds(false);
    }
  };
  edge.addEventListener(
    "pointerdown",
    (event) => {
      if (event.button === 0) {
        event.preventDefault();
        edge.setPointerCapture(event.pointerId);
        holds(true);
      }
    },
    { signal },
  );
  edge.addEventListener(
    "pointermove",
    (event) => {
      if (edge.hasPointerCapture(event.pointerId)) {
        drags(event);
        draws();
      }
    },
    { signal },
  );
  edge.addEventListener("pointerup", ends(drops), { signal });
  edge.addEventListener("pointercancel", ends(cancels), { signal });
}
