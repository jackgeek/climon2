// A test that goes through every panel and state of the page has to know that
// it left none out, also of those that come later. The page itself says which
// there are: each part of the document that has an ID, and each ID, class and
// attribute by which the stylesheet tells one thing from another. `Seen` keeps
// which of them were in sight while the test looked, and names the others.
import type { Locator, Page } from "@playwright/test";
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

  /**
   * `absent` are the parts that the page does not have on the way, each with
   * all that is in it. `unseen` are those that nobody ever sees, by
   * themselves: what is in a part that is hidden now is still to be seen.
   */
  constructor(
    private readonly absent: readonly string[],
    private readonly unseen: readonly string[],
  ) {}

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
    const never = [...this.absent, ...this.unseen];
    const missed = this.all.filter((part) => !this.seen.has(part) && !this.nowhere.has(part) && !never.includes(part));
    return [...missed, ...never.filter((part) => this.seen.has(part)).map((part) => `${part} is not absent`)];
  }
}

/**
 * How `part` looks to who sees no colours: its text and that of its marks,
 * which frames and lines it has, where its parts are, and the shapes in it.
 * What is behind it is a colour, and is left out.
 */
export function uncoloured(part: Locator): Promise<string> {
  return part.evaluate((part) => {
    const style = (one: Element, mark?: string) => {
      const now = getComputedStyle(one, mark);
      const lines = ["borderTopWidth", "borderBottomWidth", "borderLeftWidth", "outlineStyle", "outlineWidth", "fontWeight", "textDecorationLine", "width", "height"] as const;
      const frame = now.borderTopColor === "rgba(0, 0, 0, 0)" ? "no frame" : "";
      return [now.content, frame, now.boxShadow.replaceAll(/rgba\(0, 0, 0, 0\)[^,]*|rgba?\([^)]*\)/g, ""), now.transform, now.insetInlineStart, ...lines.map((line) => now[line])].join(" ");
    };
    const seen = [part, ...part.querySelectorAll("*")].filter((one) => one.checkVisibility());
    const marks = (one: Element) => ["::before", "::after"].filter((mark) => !["none", "normal"].includes(getComputedStyle(one, mark).content)).map((mark) => style(one, mark));
    const looks = seen.map((one) => [one.getAttribute("d") ?? "", style(one), ...marks(one)].join("; "));
    return [(part as HTMLElement).innerText, ...looks].join("\n");
  });
}

/**
 * What Chromium tells assistive technology of `part`: its name, and each state
 * that it says of it. It gives a test no `aria-current`, which is read from
 * the part.
 */
export async function told(part: Locator): Promise<string> {
  const session = await part.page().context().newCDPSession(part.page());
  const mark = "data-told";
  await part.evaluate((part, mark) => part.setAttribute(mark, ""), mark);
  const { root } = await session.send("DOM.getDocument");
  const { nodeId } = await session.send("DOM.querySelector", { nodeId: root.nodeId, selector: `[${mark}]` });
  const { nodes } = await session.send("Accessibility.getPartialAXTree", { nodeId, fetchRelatives: false });
  await part.evaluate((part, mark) => part.removeAttribute(mark), mark);
  await session.detach();
  const [{ name, description, properties = [] }] = nodes;
  const states = properties.filter((one) => !["focused", "focusable"].includes(one.name)).map((one) => `${one.name}=${JSON.stringify(one.value.value)}`);
  const current = await part.getAttribute("aria-current");
  return [name?.value, `current=${current}`, description?.value, ...states].join("\n");
}
