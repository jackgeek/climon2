// The take control screen (WSEL-01, WSEL-09; resolution #239, items 3 and
// 9; #1137): what a web view shows of a session that another web view or
// another client holds. It has nothing of the session, the web monitor's
// words for it, and a Take control button.
//
// Take control acts once for each press that the web monitor has not
// answered: a second press before the request's `result`, or before the
// web monitor says how the session stands now, asks for nothing. After
// either the button can be pressed again, because a request that changed
// nothing brings no new `selection`. The web monitor decides who holds a
// session, and takes control once for a session, however often it is asked.
//
// A user who comes to the page wants to see its session, and there is only
// ever one user: whoever has the session meanwhile, it is taken for them once
// (#2578). That is when they open the page, come back to it, or it reloads
// itself under their eyes. A session that is taken from a page that is there
// stays taken, so two pages or a page and a terminal never take it in turns.
import type { Selection } from "./messages";

/** What the take control screen shows. */
export type Screen = {
  /** The web monitor's words for why the session is not shown. */
  says: string;
  /** Whether Take control can be pressed: not while a press waits for the web monitor. */
  armed: boolean;
};

export class TakeControl {
  /** What the web monitor had said at the press that still waits for its answer. */
  private pressed: Selection | undefined;
  /** The number of the last press's request. */
  private request: number | undefined;

  /** `take` asks the web monitor to take control of a session, and returns the request's number. */
  constructor(private readonly take: (session: string) => number) {}

  /** The take control screen for `selection`, when that is what the web view shows. */
  screen(selection: Selection | undefined): Screen | undefined {
    if (selection?.view !== "placeholder" || selection.session === null) {
      return undefined;
    }
    return { says: selection.message ?? "", armed: selection !== this.pressed };
  }

  /** The user pressed Take control on what the web view shows of `selection`. */
  press(selection: Selection | undefined): void {
    if (selection?.session && this.screen(selection)?.armed) {
      this.pressed = selection;
      this.request = this.take(selection.session);
    }
  }

  /** The web monitor answered the request `request`, with whatever result. */
  answered(request: number): void {
    if (request === this.request) {
      this.pressed = undefined;
    }
  }
}

/** Whether the user came to the page and has not seen a session on it since. */
export class Arrival {
  private waits: boolean;

  constructor(private visible: boolean) {
    this.waits = visible;
  }

  /** Whether the page can be seen now. */
  seen(visible: boolean): void {
    if (visible !== this.visible) {
      this.visible = visible;
      this.waits = visible;
    }
  }

  /** The web monitor is there, and what it said last is `selection`: a page that has its session is not to take it later. One that is shown may still wait for whether it gets it back. */
  hears(selection: Selection | undefined): void {
    this.waits &&= selection?.control !== "controlling";
  }

  /** Whether to take the session of `selection` for the user, which is so once. */
  takes(selection: Selection | undefined): boolean {
    const takes = this.waits && selection?.view === "placeholder" && selection.session !== null;
    this.waits &&= !takes;
    return takes;
  }
}
