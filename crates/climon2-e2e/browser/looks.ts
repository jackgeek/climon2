// A test that goes through every panel and state of the page has to know that
// it left none out, also of those that come later. The page itself says which
// there are: each part of the document that has an ID, and each ID, class and
// attribute by which the stylesheet tells one thing from another. `Seen` keeps
// which of them were in sight while the test looked, and names the others.
import type { Page } from "@playwright/test";
import type { WebMonitor } from "./web-monitor";

/** What the page shows a session with, and what a test alone puts there. */
const FOREIGN = /xterm|composition-view/;

/** Every part and state that the document of `web` and the stylesheet of `page` have, each as a selector. */
async function parts(page: Page, web: WebMonitor): Promise<string[]> {
  // As it is served, before the script took anything out of it or put anything in.
  const served = await (await fetch(web.address)).text();
  const document = [...served.matchAll(/\sid="([^"]+)"/g)].map(([, id]) => `#${id}`);
  const told = await page.evaluate(() => {
    const read = (rules: CSSRuleList): string[] =>
      [...rules].flatMap((rule) => [
        ...(rule instanceof CSSStyleRule ? [rule.selectorText] : []),
        ...("cssRules" in rule ? read(rule.cssRules as CSSRuleList) : []),
      ]);
    return [...window.document.styleSheets].filter(({ href }) => href).flatMap(({ cssRules }) => read(cssRules));
  });
  // What the terminal's own part of the stylesheet has is left out by the whole of its selectors.
  const own = told.flatMap((selectors) => selectors.split(",")).filter((selector) => !FOREIGN.test(selector));
  const styled = own.flatMap((selector) => [...selector.matchAll(/[#.][a-z][\w-]*|\[[^\]]+\]/gi)].map(([part]) => part));
  return [...new Set([...document, ...styled])].filter((part) => !FOREIGN.test(part)).sort();
}

/** Of `parts` those that are only in what `absent` selects, wherever `page` has them now. */
function within(page: Page, parts: readonly string[], absent: string): Promise<string[]> {
  return page.evaluate(
    ({ parts, absent }) =>
      parts.filter((part) => {
        const all = [...document.querySelectorAll(part)];
        return all.length > 0 && all.every((one) => one.closest(absent));
      }),
    { parts, absent },
  );
}

/** Which of `parts` are in sight in `page` now: with some room, and not left out by any style. */
function inSight(page: Page, parts: readonly string[]): Promise<string[]> {
  return page.evaluate(
    (parts) =>
      parts.filter((part) =>
        [...document.querySelectorAll(part)].some((one) => {
          const { width, height } = one.getBoundingClientRect();
          return width > 0 && height > 0 && one.checkVisibility({ visibilityProperty: true });
        }),
      ),
    parts,
  );
}

/** What of the page was in sight while a test went through it. */
export class Seen {
  private all: string[] = [];
  private readonly seen = new Set<string>();
  private readonly nowhere = new Set<string>();

  /** `absent` are the parts that the page does not show on the way, each with all that is in it. */
  constructor(private readonly absent: readonly string[]) {}

  /** Looks at `page`, which `web` serves. */
  async looks(page: Page, web: WebMonitor): Promise<void> {
    if (this.all.length === 0) {
      this.all = await parts(page, web);
    }
    (await inSight(page, this.all)).forEach((part) => this.seen.add(part));
    (await within(page, this.all, this.absent.join())).forEach((part) => this.nowhere.add(part));
  }

  /** The parts and states that were never in sight, but for those that are absent, and the absent ones that were. */
  get missed(): string[] {
    const absent = (part: string) => this.nowhere.has(part) || this.absent.includes(part);
    const unseen = this.all.filter((part) => !this.seen.has(part) && !absent(part));
    return [...unseen, ...this.absent.filter((part) => this.seen.has(part)).map((part) => `${part} is not absent`)];
  }
}
