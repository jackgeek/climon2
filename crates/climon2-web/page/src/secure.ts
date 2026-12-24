// The page runs only where the browser gives it a secure context: at an
// `https://` address, or at `localhost` (spec #1300, Serving; ADR 0017).
// Anywhere else it does nothing but say so: it reads and keeps nothing,
// makes no key, and asks the web monitor for nothing more.
//
// This is the first thing the script decides, before any other part of the
// page is made, once the browser has taken the page's stylesheet: a page
// whose stylesheet the browser refused does not start at all.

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

/** A stylesheet's rules. */
interface Rules {
  readonly cssRules: { readonly length: number };
}

/** What the page uses of the document's link to its stylesheet. */
export interface Sheet {
  /** The stylesheet, whose rules a browser may refuse to give before it has come. */
  readonly sheet: Rules | null;
  addEventListener(type: "load", listener: () => void, options: { once: true }): void;
}

/**
 * Calls `start` once the browser has taken the stylesheet that `link`
 * names, so that its rules are in the page: at once when it has, and when
 * it comes otherwise. The document states the hash of its stylesheet, and a
 * browser refuses bytes that are not those: then, and for a document with
 * no link, `start` is never called, and the document goes on saying that
 * climon2 could not start. A browser that refused the file may keep a
 * stylesheet with no rule in its place, which is none.
 */
export function styled(link: Sheet | null, start: () => void): void {
  /** Starts if the rules are there, and says whether they are. */
  const taken = (): boolean => {
    try {
      // No stylesheet, and one whose rules the browser does not give, end
      // this in the same way: nothing starts.
      const { cssRules } = (link as Sheet).sheet as Rules;
      if (cssRules.length > 0) {
        start();
        return true;
      }
    } catch {
      // Not there.
    }
    return false;
  };
  if (!taken()) {
    link?.addEventListener("load", taken, { once: true });
  }
}
