// Keeps the browser from putting the screen to sleep while the page wants
// that (#1934), with a screen wake lock. When it is wanted is `watched` in
// viewing.ts.
//
// A lock is the browser's to give: it answers in its own time, may refuse,
// and may take a lock back at any time, as it does when the page is hidden.
// So the page asks once each time it comes to want one, and one request is
// under way at most. A refusal changes nothing that the user sees.

/** What the page uses of a screen wake lock. */
type Lock = Pick<WakeLockSentinel, "released" | "release">;

export class Awake {
  private wanted = false;
  /** Whether a lock came to be wanted since the last request was made. */
  private due: boolean | undefined;
  private asking = false;
  private lock: Lock | undefined;

  /** `request` asks the browser for a lock. */
  constructor(private readonly request: () => Promise<Lock>) {}

  /** The page wants the screen kept on from now, or no longer. */
  wants(wanted: boolean): void {
    if (wanted === this.wanted) {
      return;
    }
    this.wanted = wanted;
    this.due = wanted;
    if (!wanted) {
      void this.lock?.release();
      this.lock = undefined;
    } else if (!this.asking) {
      void this.ask();
    }
  }

  /** Asks for a lock, and again if one came to be wanted anew while the request was refused. */
  private async ask(): Promise<void> {
    this.asking = true;
    while (this.due) {
      this.due = false;
      this.took(await this.request().catch(() => undefined));
    }
    this.asking = false;
  }

  /** The browser answered with `lock`, or refused. */
  private took(lock: Lock | undefined): void {
    if (!lock || lock.released) {
      return;
    }
    if (this.wanted) {
      this.lock = lock;
      this.due = false;
    } else {
      void lock.release();
    }
  }
}
