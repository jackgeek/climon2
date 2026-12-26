// What holds of the page for assistive technology, whatever it shows (WACC-01
// of the web monitor acceptance documents; resolution #1141, items 1 to 3,
// 58 and 59): it breaks no rule of WCAG 2.2 level AA that the rules engine
// axe-core knows, and the browser has a name and a role for every control.
//
// The engine is in the tests alone. It is put into the page by the browser's
// developer tools, which the page's policy has no part in, and never by the
// page (ADR 0021). Its version and its hash are pinned with the other tools of
// the page tests.
//
// What the engine cannot judge is held elsewhere: that no state is told by
// colour alone in `accessibility.spec.ts`, and what a panel hides in
// `modal.spec.ts`.
import type { Page } from "@playwright/test";
import axe from "axe-core";

/** The engine's names for WCAG 2.0, 2.1 and 2.2 at the levels A and AA. */
const LEVEL_AA = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22a", "wcag22aa"];

/** The roles of what a user acts on (WAI-ARIA 1.2, widget roles). */
const CONTROLS = [
  ..."button checkbox combobox grid gridcell link listbox menuitem option radio searchbox".split(" "),
  ..."separator slider spinbutton switch tab textbox treeitem".split(" "),
];

/** The roles that say of what can have the focus only that it holds something. */
const NO_ROLE = ["generic", "none", "presentation", "Unknown"];

/**
 * The engine, whose own turns do not wait for the page's clock, which stands
 * still. It puts work off until later with timers of no time at all. Every
 * other timer of it only gives up on what does not come.
 */
const ENGINE = `((setTimeout, clearTimeout) => {
  ${axe.source}
})((later, time) => time > 0 || queueMicrotask(later), () => {})`;

/** What is wrong with a part of the page: the rule, and the part. */
export type Fault = { rule: string; part: string };

/** What of `page` breaks a rule of WCAG 2.2 level AA, as far as the engine can tell. */
export async function broken(page: Page): Promise<Fault[]> {
  if (!(await page.evaluate(() => "axe" in globalThis))) {
    await page.evaluate(ENGINE);
  }
  return page.evaluate(async (tags) => {
    // What changes for a moment is looked at as it is before and after that, and not somewhere on the way.
    document.getAnimations().forEach((one) => Number.isFinite(one.effect?.getComputedTiming().endTime) && one.finish());
    const { axe } = globalThis as unknown as { axe: typeof import("axe-core") };
    const { violations } = await axe.run(document, {
      runOnly: { type: "tag", values: tags },
      resultTypes: ["violations"],
      // All that the page asks for is there already, and the page's clock stands still.
      preload: false,
    });
    return violations.flatMap(({ id, nodes }) => nodes.map(({ target }) => ({ rule: id, part: target.join(" ") })));
  }, LEVEL_AA);
}

/** Each control of `page` for which Chromium gives assistive technology no name, and each part that can have the focus for which it gives no role. */
export async function unnamed(page: Page): Promise<Fault[]> {
  const session = await page.context().newCDPSession(page);
  const { nodes } = await session.send("Accessibility.getFullAXTree");
  const faults: Fault[] = [];
  for (const { ignored, role, name, properties = [], backendDOMNodeId } of nodes) {
    const called = `${role?.value}`;
    const focusable = properties.some((one) => one.name === "focusable" && one.value.value === true);
    const nameless = !name?.value && (focusable || CONTROLS.includes(called));
    // The document itself is named by its title.
    if (ignored || called === "RootWebArea" || !(nameless || (focusable && NO_ROLE.includes(called)))) {
      continue;
    }
    const { node } = await session.send("DOM.describeNode", { backendNodeId: backendDOMNodeId });
    const { attributes = [], localName } = node;
    faults.push({ rule: nameless ? "no name" : "no role", part: `${localName} ${attributes.join(" ")} (${called})` });
  }
  await session.detach();
  return faults;
}
