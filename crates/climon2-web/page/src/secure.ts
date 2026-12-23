// The page runs only where the browser gives it a secure context: at an
// `https://` address, or at `localhost` (spec #1300, Serving; ADR 0017).
// Anywhere else it does nothing but say so: it reads and keeps nothing,
// makes no key, and asks the web monitor for nothing more.
//
// This is the first thing the script decides, before any other part of the
// page is made.

/** What the page is opened with. */
export type Opening = {
  /**
   * Whether its context is secure, as the browser says with
   * `isSecureContext`. A browser that does not say is taken to say no.
   */
  secure: boolean | undefined;
  /** Makes the page and starts it. */
  run(): void;
  /** Says why the page does not run here and what to do, and nothing else. */
  refuse(): void;
};

/** Opens the page: it runs in a secure context, and refuses in any other. */
export function secured({ secure, run, refuse }: Opening): void {
  if (secure === true) {
    run();
  } else {
    refuse();
  }
}
