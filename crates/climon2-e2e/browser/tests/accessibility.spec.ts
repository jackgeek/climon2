// WACC-01 at the Page layer (#1427): no panel and no state of the page
// breaks a rule of WCAG 2.2 level AA, in either layout, and every control has
// a name and a role. Every expectation is written from that row and from
// resolution #1141 (items 1 to 3, 29, 42, 58 and 59).
//
// `WALKS` (places.ts) is the list of the panels and states. That it leaves
// none out is held here too: every part of the document and every state that
// the stylesheet knows has to be in sight on the way (looks.ts). A ticket
// that adds one adds it to a walk.
import type { Browser, Locator, Page } from "@playwright/test";
import { relay, row, sessions, tell } from "../fed";
import { type Clocks, expect, test } from "../harness";
import { Seen, told, uncoloured } from "../looks";
import { PHONE } from "../phone";
import { DEVICES, DIALOGS, type Device, type Visit, WALKS, begins, reaches, selection } from "../places";
import { resizeWindow } from "../room";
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
  // #1428: what is out of date is dimmed, and how much is for that ticket. The
  // engine cannot tell what is behind the texts of the strip, which are dimmed too.
  { rule: "color-contrast", part: /^(\.links|#links-notice)$/, when: "#view.stale", on: ["wide"] },
  // The bar of a lost connection lies over the button, and lets every press through.
  { rule: "target-size", part: /^#commands$/, when: "#view.stale", on: ["wide"] },
];

/** Parts that are never to be seen: the words that describe the session's field to a screen reader, and what takes a part out of sight. */
const UNSEEN = ["#terminal-ways", "[hidden]", ".elsewhere", ".left-out", ".off"];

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
    const seen = new Seen(absent, UNSEEN);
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

/** The parts of one kind that differ in their state alone, and where they are. */
type Alike = { of: string; reach(visit: Visit): Promise<void>; parts(page: Page): Locator[] };

const HEARD = ["running", "needs_attention", "idle", "succeeded", "failed_exit", "disconnected"];
/** A session in each status, all with the one title. */
const EACH = HEARD.map((state, order) => row(`${order + 1}`, { title: "the title", state, letter: state === "needs_attention" ? "!" : state[0].toUpperCase(), status: state.replaceAll("_", " "), order }));

const ALIKE: Alike[] = [
  {
    of: "the statuses in the sessions list",
    async reach(visit) {
      await tell(visit.page, [sessions(EACH)]);
      await reaches(visit, "list");
    },
    parts: (page) => EACH.map((_, at) => page.locator("#list-rows [data-session]").nth(at)),
  },
  {
    of: "the tab that is open and another",
    reach: (visit) => reaches(visit, "settings-panel"),
    parts: (page) => [page.locator("#tab-this-browser"), page.locator("#tab-passkeys")],
  },
  {
    of: "a switch that is on and one that is off",
    async reach(visit) {
      await reaches(visit, "settings-panel");
      await visit.page.locator("#tab-notifications").click();
    },
    parts: (page) => [page.locator("#notifications-on"), page.locator("#notifications-hide")],
  },
  {
    of: "a relay that is linked and one that is not",
    async reach(visit) {
      const down = { down: true, state: "link_lost", label: "link lost" };
      await tell(visit.page, [{ type: "relays", rows: [relay("aa".repeat(32), "yak"), relay("bb".repeat(32), "yak"), relay("cc".repeat(32), "yak", down)], notice: false }]);
      await reaches(visit, "links-panel");
    },
    // The first one is expanded.
    parts: (page) => [page.locator("#links-rows .relay").nth(1), page.locator("#links-rows .relay").nth(2)],
  },
  {
    of: "the colour that is chosen and another",
    async reach({ page }) {
      await page.locator("#terminal textarea").focus();
      await page.keyboard.press("Control+e");
      await expect(page.locator("#annotations-drawer")).toBeVisible();
    },
    parts: (page) => [page.locator('#annotations-colour [aria-selected="true"]'), page.locator('#annotations-colour [aria-selected="false"][style]').first()],
  },
];

for (const device of DEVICES.filter(({ name }) => ["computer", "phone"].includes(name))) {
  test(`WACC-01: no state is told by its colour alone, nor kept from assistive technology: ${device.name}`, async ({ browser, web, clocks, used }) => {
    const page = await on(browser, clocks, device);
    const visit: Visit = { page, web, clocks, used, device, look: () => Promise.resolve() };
    /** Holds that each look of `each`, and what is told of it, is another. */
    const differ = (of: string, each: string[]) => expect(new Set(each).size, `${of}:\n${each.join("\n---\n")}`).toBe(each.length);
    for (const { of, reach, parts } of ALIKE) {
      await test.step(of, async () => {
        await begins(visit);
        await reach(visit);
        const all = parts(page);
        differ(`${of}, seen`, await Promise.all(all.map(uncoloured)));
        const names: string[] = [];
        for (const one of all) {
          names.push(await told(one));
        }
        differ(`${of}, told`, names);
      });
    }

    // A state that one part goes through.
    const size = device.use.viewport as { width: number; height: number };
    await begins(visit);
    const goes = async (of: string, part: Locator, ...steps: (() => Promise<unknown>)[]) => {
      const [seen, heard] = [[await uncoloured(part)], [await told(part)]];
      for (const step of steps) {
        await step();
        seen.push(await uncoloured(part));
        heard.push(await told(part));
      }
      differ(`${of}, seen`, seen);
      differ(`${of}, told`, heard);
    };
    // The highlight of each list, and what has it without the keyboard.
    for (const [id, field, rows, tab] of [
      ["list", "#search", "#list-rows [aria-selected]"],
      ["list", "#palette-search", "#palette-rows [role=option]", "Commands"],
      ["list", "#keys-search", "#keys-rows [role=option]", "Keys"],
      ["links-panel", "#links-rows .relay", "#links-rows .relay"],
    ] as const) {
      // The tabs are there in the phone layout.
      if (tab) {
        await resizeWindow(page, PHONE.width, PHONE.height);
      }
      await DIALOGS[id](tab ? { ...visit, device: { ...device, phone: true } } : visit);
      if (tab) {
        await page.getByRole("tab", { name: tab, exact: true }).click();
      }
      await page.locator(field).first().focus();
      const second = page.locator(rows).nth(1);
      await expect(second).toBeVisible();
      await goes(`one of ${rows} that is highlighted and not`, second, () => page.keyboard.press("ArrowDown"));
      await page.keyboard.press("Escape");
      await resizeWindow(page, size.width, size.height);
    }
    if (device.touch) {
      const key = page.locator('#key-row [data-key="Ctrl"]');
      await goes("a modifier that is not armed, armed and locked", key, () => key.click(), () => key.click());
      await key.click();
    } else {
      const each = EACH.map((_, at) => page.locator("#sessions button").nth(at));
      await tell(page, [sessions(EACH)]);
      for (const narrow of [false, true]) {
        if (narrow) {
          await page.locator("#collapse").click();
        }
        differ("the statuses in the sidebar, seen", await Promise.all(each.slice(1).map(uncoloured)));
        const names: string[] = [];
        for (const one of each) {
          names.push(await told(one));
        }
        differ("the statuses in the sidebar, told", names);
        await goes(
          "a session that is shown and one that is not",
          each[1],
          () => tell(page, [selection("live", "controlling", { session: "2" })]),
        );
        await tell(page, [selection()]);
      }
    }
  });
}
