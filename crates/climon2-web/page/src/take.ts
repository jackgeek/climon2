// The take control screen (WSEL-01, WSEL-09; resolution #239, items 3 and
// 9; #1137): what a web view shows of a session that another web view or
// another client holds. It has nothing of the session, the web monitor's
// words for it, and a Take control button.
//
// Take control acts once for each thing the web monitor said of the
// session: a second press before the web monitor says how the session
// stands now asks for nothing. The web monitor decides who holds a session,
// and takes control once for a session, however often it is asked.
import type { Selection } from "./messages";

/** What the take control screen shows. */
export type Screen = {
  /** The web monitor's words for why the session is not shown. */
  says: string;
  /** Whether Take control can be pressed: not while a press waits for the web monitor. */
  armed: boolean;
};

export class TakeControl {
  /** What the web monitor had said when Take control was pressed last. */
  private pressed: Selection | undefined;

  /** `take` asks the web monitor to take control of a session. */
  constructor(private readonly take: (session: string) => void) {}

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
      this.take(selection.session);
    }
  }
}
