// What a page does that is of another build than the web monitor's (web view
// protocol, Versions): it reloads itself once, and stops when the page it
// then gets is of another build too, so it never reloads in a loop.
//
// Across that one reload the tab keeps a marker in its session storage,
// which the next page deletes as it reads it. Nothing else is ever stored
// there but the like marker of foreign.ts (docs/for-humans/threat-model.md).

/** The marker's name. It holds nothing yet but that the page reloaded itself. */
const MARKER = "reloaded";

/** What the browser's tab is to the page. */
export type Tab = {
  /** The tab's session storage. It throws where the browser allows none. */
  storage(): Pick<Storage, "getItem" | "setItem" | "removeItem">;
  /** Loads the page again. */
  reload(): void;
  /** Shows that the page is out of date, with a Reload button and nothing else. */
  stop(): void;
};

/** The page's build beside the web monitor's. */
export class Versions {
  /**
   * Whether the page is here because it reloaded itself, and the web
   * monitor has not taken it since.
   */
  private reloaded: boolean;

  constructor(private readonly tab: Tab) {
    this.reloaded = this.unmarked();
  }

  /** The web monitor took the page, so the two are of one build. */
  match(): void {
    this.reloaded = false;
  }

  /** The web monitor is of another build. */
  differ(): void {
    if (this.reloaded) {
      this.tab.stop();
      return;
    }
    try {
      this.tab.storage().setItem(MARKER, "");
    } catch {
      // The next page could not tell that it was reloaded.
      this.tab.stop();
      return;
    }
    this.tab.reload();
  }

  /**
   * The object that `answer`, to a `POST`, holds: an empty one when the
   * request was refused, and null when it was because the page is of
   * another build.
   */
  async read(answer: Pick<Response, "status" | "json">): Promise<{ result?: unknown } | null> {
    if (answer.status === 409) {
      this.differ();
      return null;
    }
    if (answer.status !== 200) {
      return {};
    }
    this.match();
    return answer.json();
  }

  /**
   * Reads the marker and deletes it: whether the page before this one left
   * it. A page that cannot tell takes it that it did.
   */
  private unmarked(): boolean {
    try {
      const storage = this.tab.storage();
      const found = storage.getItem(MARKER) !== null;
      storage.removeItem(MARKER);
      return found;
    } catch {
      return true;
    }
  }
}
