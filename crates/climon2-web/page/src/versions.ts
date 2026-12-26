// What a page does that is of another build than the web monitor's (web view
// protocol, Versions; resolution #1015, items 25 and 26): it reloads itself
// once, and stops when the page it then gets is of another build too, so it
// never reloads in a loop. A page that holds text which the user has neither
// inserted nor saved does not reload: it shows the text, and waits for its
// user.
//
// Across that one reload the tab keeps a marker in its session storage,
// which the next page deletes as it reads it. By it that page has its
// session back as one that connects again by itself, and takes it from
// nobody. Nothing else is ever stored there but the like marker of
// foreign.ts (docs/for-humans/threat-model.md).

/** The marker's name. It holds the reference of the session that the page showed last, or nothing: it says that the page reloaded itself. */
const MARKER = "reloaded";

/** A text that the user typed and has neither inserted nor saved, and what the page calls the field that it was in. */
export type Held = { name: string; text: string };

/** What a page that reloaded itself comes back to: the session that it showed last, if it showed any. */
export type Resumed = { session: string | null };

/** What the browser's tab is to the page. */
export type Tab = {
  /** The tab's session storage. It throws where the browser allows none. */
  storage(): Pick<Storage, "getItem" | "setItem" | "removeItem">;
  /** Loads the page again. */
  reload(): void;
  /** Shows that the page is out of date, with a Reload button and nothing else. */
  stop(): void;
  /** The session that the page showed last, by its reference. */
  session(): string | null;
  /** What the user typed that a reload would lose. */
  held(): readonly Held[];
  /** Shows `held` and that climon2 was upgraded, with a Reload button, and waits for the user. */
  waits(held: readonly Held[]): void;
};

/** The page's build beside the web monitor's. */
export class Versions {
  /**
   * Whether the page is here because it reloaded itself, and the web
   * monitor has not taken it since.
   */
  private reloaded: boolean;
  /** What the page comes back to, if it is here because it reloaded itself. */
  readonly resumed: Resumed | null;

  constructor(private readonly tab: Tab) {
    const left = this.unmarked();
    this.reloaded = left !== null;
    this.resumed = left ?? null;
  }

  /** The web monitor took the page, so the two are of one build. */
  match(): void {
    this.reloaded = false;
  }

  /** The web monitor is of another build. What the user typed comes before all else: only they give it up. */
  differ(): void {
    const { tab } = this;
    const held = tab.held();
    if (held.length > 0) {
      tab.waits(held);
    } else if (this.reloaded || !this.marked()) {
      tab.stop();
    } else {
      tab.reload();
    }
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

  /** Leaves the marker for the next page. False where the browser does not keep it. */
  private marked(): boolean {
    let kept = false;
    try {
      this.tab.storage().setItem(MARKER, this.tab.session() ?? "");
      kept = true;
    } catch {
      // The next page could not tell that it was reloaded.
    }
    return kept;
  }

  /**
   * Reads the marker and deletes it: what the page before this one left,
   * null where it left none, and undefined where the browser does not say.
   */
  private unmarked(): Resumed | null | undefined {
    let left: Resumed | null | undefined;
    try {
      const storage = this.tab.storage();
      const found = storage.getItem(MARKER);
      storage.removeItem(MARKER);
      left = found === null ? null : { session: found || null };
    } catch {
      // A page that cannot tell takes it that it is here by a reload, and has no session to come back to.
    }
    return left;
  }
}
