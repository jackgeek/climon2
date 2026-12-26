// WACC-01 at the Page layer (#1427): no panel and no state of the page
// breaks a rule of WCAG 2.2 level AA, in either layout, and every control has
// a name and a role. Every expectation is written from that row and from
// resolution #1141 (items 1 to 3, 29, 42, 58 and 59).
//
// `WALKS` (places.ts) is the list of the panels and states. That it leaves
// none out is held here too: every part of the document and every state that
// the stylesheet knows has to be in sight on the way (looks.ts). A ticket
// that adds one adds it to a walk.
import type { Browser, Page } from "@playwright/test";
import { type Clocks, expect, test } from "../harness";
import { Seen } from "../looks";
import { DEVICES, type Device, WALKS } from "../places";
import { type Fault, broken, unnamed } from "../rules";

/**
 * What the rules engine finds and is let pass: one rule, for one part, and
 * where the page is `when`, if that is named. It is no fault of the page's, or
 * the owner decided it, or it is left to the ticket that is named. Each is
 * found in the layouts of `on`: one that is found no more is taken out here.
 */
const PASSED: { rule: string; part: RegExp; when?: string; on: string[] }[] = [
  // The one departure (item 3): a phone does not zoom the web view, unless its user has it do so.
  { rule: "meta-viewport", part: /^meta\[name="viewport"\]$/, when: "#view.phone:not([hidden])", on: ["phone"] },
  // The name of a row begins with the command, which is its label, and says of
  // each of its keys which of the columns it is in.
  { rule: "label-content-name-mismatch", part: /^#binding-/, on: ["wide", "phone"] },
  // #1428: what is out of date is dimmed, and how much is for that ticket.
  { rule: "color-contrast", part: /^(#strip-label > \.label|#strip-status > \.status|\.links|#links-notice)$/, when: "#view.stale", on: ["wide", "phone"] },
  // The bar of a lost connection lies over the button, and lets every press through.
  { rule: "target-size", part: /^#commands$/, when: "#view.stale", on: ["wide"] },
];

/** Parts that are never to be seen: the words that describe the session's field to a screen reader, and what takes a part out of sight. */
const UNSEEN = ["#terminal-ways", "[hidden]", ".in-row", ".left-out", ".off"];

/** The parts that a layout does not have, each with all that is in it. */
const ABSENT = {
  wide: ["#strip", "#tabs", ".more", ".phone", ".no-zoom"],
  phone: ["#sidebar", "#header", "#show-drawers", "#annotations-edge", "#annotations", "#away", "#list-title", "#keys-heads", "#links-heads"],
};

/** A page on `device`, whose clock stands still with the others. */
async function on(browser: Browser, clocks: Clocks, { use }: Device): Promise<Page> {
  const page = await (await browser.newContext(use)).newPage();
  await clocks.joins(page);
  return page;
}

for (const [layout, absent] of Object.entries(ABSENT)) {
  test(`WACC-01: no panel or state breaks a rule of WCAG 2.2 AA, and each control has a name and a role: ${layout} layout`, async ({ browser, web, clocks, used }) => {
    const faults: string[] = [];
    const passed = new Set<object>();
    const seen = new Seen([...UNSEEN, ...absent]);
    const judges = async (page: Page, where: string, { rule, part }: Fault) => {
      const pass = PASSED.find((one) => one.rule === rule && one.part.test(part));
      if (pass && (!pass.when || (await page.locator(pass.when).count()) > 0)) {
        passed.add(pass);
      } else {
        faults.push(`${where}: ${rule}: ${part}`);
      }
    };
    for (const device of DEVICES.filter(({ phone }) => phone === (layout === "phone"))) {
      for (const [name, walk] of Object.entries(WALKS)) {
        const page = await on(browser, clocks, device);
        const look = async (place: string) => {
          await seen.looks(page, web);
          for (const fault of [...(await broken(page)), ...(await unnamed(page))]) {
            await judges(page, `${device.name}, ${place}`, fault);
          }
        };
        await test.step(`${device.name}: ${name}`, () => walk({ page, web, clocks, used, device, look }));
      }
    }
    expect(faults).toEqual([]);
    expect([...passed]).toEqual(expect.arrayContaining(PASSED.filter(({ on }) => on.includes(layout))));
    // Each panel and state was looked at. One that is new is brought into sight by a walk (places.ts).
    expect(seen.missed).toEqual([]);
  });
}
