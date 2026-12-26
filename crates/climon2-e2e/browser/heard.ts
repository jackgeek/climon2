// What a screen reader hears of the page by itself: what comes into a live
// region, once for each time (WAI-ARIA 1.2, "Live Region Attributes"). No
// screen reader runs here. `listens` reads the document as a browser does
// for one, and the tests read what it noted. How a real one speaks is a
// manual check.
import type { Page } from "@playwright/test";

/** One announcement: how urgent it is, and what is said. */
export type Heard = [urgency: "polite" | "assertive", text: string];

declare global {
  /** What was announced in the page and is not read yet. */
  var announcements: Heard[];
}

/** Notes from now on what the live regions of `page` say. A region that is not shown says nothing. */
export async function listens(page: Page): Promise<void> {
  await page.evaluate(() => {
    globalThis.announcements = [];
    const REGIONS = "[aria-live], [role=status], [role=alert], [role=log]";
    const IMPLIED: Record<string, string | undefined> = { status: "polite", log: "polite", alert: "assertive" };
    const urgency = (region: Element) => region.getAttribute("aria-live") ?? IMPLIED[region.getAttribute("role") ?? ""];
    const around = (node: Node) => (node instanceof Element ? node : node.parentElement)?.closest(REGIONS) ?? null;
    /** The text below `node` that is of `region` itself and can be seen, or is out of sight for a screen reader alone. */
    const text = (node: Node, region: Element) => {
      const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
      const said: string[] = [];
      for (let one: Node | null = node instanceof Text ? node : walker.nextNode(); one; one = walker.nextNode()) {
        if (around(one) === region && one.parentElement?.checkVisibility({ visibilityProperty: true })) {
          said.push(one.textContent ?? "");
        }
      }
      return said.join(" ").replace(/ +/g, " ").trim();
    };
    /** What a change may have brought into sight. */
    const changed = ({ type, target, addedNodes }: MutationRecord) => (type === "childList" ? [...addedNodes] : [target]);
    new MutationObserver((records) => {
      const news = new Map<Element, Set<Node>>();
      for (const node of records.flatMap(changed)) {
        const region = node.isConnected ? around(node) : null;
        if (region) {
          news.set(region, (news.get(region) ?? new Set()).add(node));
        }
      }
      for (const [region, nodes] of news) {
        const live = urgency(region);
        // `status` and `alert` are said whole, unless they say otherwise. A part of a part is said with it.
        const whole = region.getAttribute("aria-atomic") !== "false" && region.getAttribute("role") !== "log";
        const parts = whole ? [region] : [...nodes].filter((one) => ![...nodes].some((other) => other !== one && other.contains(one)));
        for (const said of parts.map((one) => text(one, region))) {
          if (said && (live === "polite" || live === "assertive")) {
            announcements.push([live, said]);
          }
        }
      }
    }).observe(document, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["hidden", "class"] });
  });
}

/** What `page` announced since the last time, in order. */
export function heard(page: Page): Promise<Heard[]> {
  return page.evaluate(() => announcements.splice(0));
}
