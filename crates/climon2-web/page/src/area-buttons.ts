// The buttons that show or hide an area around the session, or have the session
// take the keyboard: those of the sidebar's edge, the one that shows the
// drawers, the take control screen's, and those that bring up a touch device's
// keyboard. What each does to the layout is layout.ts's, and where the
// keyboard goes then is the view's (view.ts).
import type { Place } from "./layout";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** Whether the only finger of `event` was lifted within `box`. */
function liftedOn(box: DOMRect, { touches, changedTouches }: TouchEvent): boolean {
  const [finger, second] = changedTouches;
  if (!finger || second || touches.length > 0) {
    return false;
  }
  const { clientX: x, clientY: y } = finger;
  return x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
}

/** What the buttons ask of the view. */
export type Areas = {
  /** Collapses the sidebar, or expands it. */
  collapses(): void;
  /** Shows the sessions. Where the keyboard goes. */
  sessions(): Place | undefined;
  /** Shows or hides the drawers. Where the keyboard goes. */
  drawers(): Place | undefined;
  /** Asks for control of the session whose take control screen is shown. */
  takes(): void;
  /** The page changed, and the keyboard goes to `place` if one is given. */
  moved(place?: Place): void;
};

/** Has every such button heard, until `signal`. */
export function hearsAreas(areas: Areas, signal: AbortSignal): void {
  // A button pressed by the keyboard has it, and may be gone afterwards.
  // The browser counts no click then.
  const pressed = (id: string, run: () => Place | undefined) =>
    element(id).addEventListener(
      "click",
      ({ detail }) => {
        const place = run();
        areas.moved(detail === 0 ? place : undefined);
      },
      { signal },
    );
  pressed("collapse", () => {
    areas.collapses();
    return undefined;
  });
  pressed("show-sessions", () => areas.sessions());
  // The keyboard that pressed it is the session's once it is shown.
  pressed("take-control-button", () => {
    areas.takes();
    return "session";
  });
  pressed("show-drawers", () => areas.drawers());
  const raises = () => {
    // The session may have the keyboard focus while the on-screen
    // keyboard is put away. Only a new focus brings it up then, and an
    // iPhone takes a field that gets it straight back for one that never
    // lost it (#2582). So another field has it in between, which is in the
    // session's place, as nothing else on the page is to notice.
    const between = document.createElement("input");
    between.className = "between";
    element("terminal").append(between);
    between.focus({ preventScroll: true });
    areas.moved("session");
    between.remove();
  };
  for (const button of ["strip-keyboard", "touch-keyboard"]) {
    element(button).addEventListener("click", raises, { signal });
    // An iPhone makes no click of two quick taps, nor of a finger that
    // slipped too far (#2582). So the finger is heard itself. The page takes
    // it, and no click comes as well.
    element(button).addEventListener(
      "touchend",
      (event) => {
        if (liftedOn(element(button).getBoundingClientRect(), event)) {
          event.preventDefault();
          raises();
        }
      },
      { signal },
    );
  }
}
