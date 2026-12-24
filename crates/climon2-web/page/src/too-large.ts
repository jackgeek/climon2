// What a web view shows of a session whose screen alone is larger than it is
// sent (WLIM-06; `web.limits.show_bytes`): nothing of the session, and the web
// monitor's words for it. The web monitor sends the session as soon as it
// fits again, so there is nothing here for the user to press.
import type { Selection } from "./messages";

/** What is shown in the session's place. */
export type Screen = {
  /** The web monitor's words for why the session is not shown. */
  says: string;
};

/** What is shown for `selection`, when its session is too large. */
export function tooLarge(selection: Selection | undefined): Screen | undefined {
  if (selection?.view !== "too_large") {
    return undefined;
  }
  return { says: selection.message ?? "" };
}
