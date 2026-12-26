// When the page's session counts as viewed as far as the page can tell, and
// what a return to it is (WSEL-07; resolutions #239, items 10 and 12, and
// #1137). This is the one place in the page that says so. Whatever comes to
// lie over the session, or takes the keyboard from it, joins `Between`.
//
// The page says it in its `report`, beside whether it can be seen, has the
// focus and is scrolled back. The web monitor adds what only it knows: that
// this web view holds the session, live, and has drawn it. Only a session
// that is viewed by all of these is told that it has the focus and has its
// attention acknowledged.
import type { Report, Selection } from "./messages";

/** What there is between the user and the session that the page shows. */
export type Between = {
  /** Snapshot mode shows a picture of the page in the session's place. */
  snapshot: boolean;
  /** A panel is open. It covers the session, whatever of it can still be seen. */
  panel: boolean;
  /** The keyboard is in the sidebar. */
  sidebar: boolean;
  /** The keyboard is in the annotations drawer. */
  annotations: boolean;
  /** Something small lies over the session's cells, such as what the page says of a paste. */
  over: boolean;
};

/** How much of the session shows with `between` before it, when the page has room for one. */
export function presence({ snapshot, panel, sidebar, annotations, over }: Between): Report["presence"] {
  if (snapshot || panel) {
    return "covered";
  }
  return [sidebar, annotations, over].includes(true) ? "glanced" : "viewed";
}

/**
 * The session to which the user comes back from browsing the sessions, when
 * `selection` is what the page shows: its attention is acknowledged once it
 * is viewed. None on the take control screen, on history, and with no
 * session.
 */
export function returned(selection: Selection | undefined): string | undefined {
  return selection?.view === "live" ? (selection.session ?? undefined) : undefined;
}

/**
 * Whether the user may be watching a session that the page shows, so that
 * the screen is kept on (awake.ts): `selection` is live, and the page is
 * `visible` and connected. The session is live under an open panel and
 * while the user is scrolled back in it too. What stands in the place of a
 * session, and what is stale, does not change: the device may sleep over it.
 */
export function watched(
  { selection, lost }: { selection: Selection | undefined; lost: boolean },
  visible: boolean,
): boolean {
  return visible && !lost && selection?.view === "live";
}
