// WACC-04 at the Page layer (#1427) for every dialog of the page: one that
// opens takes the keyboard and keeps it, hides the rest of the page from the
// keyboard, the pointer and assistive technology, and gives the keyboard back
// as it closes. Every expectation is written from that row and from
// resolution #1141 (items 16 to 19).
//
// `DIALOGS` (places.ts) says how a user opens each. A dialog of the document
// that it lacks fails here. In which order Tab goes through the panels that
// are tabs is held in `panels.spec.ts`.
import type { Browser, Page } from "@playwright/test";
import { type Clocks, expect, test } from "../harness";
import { DEVICES, DIALOGS, type Visit, begins, reaches } from "../places";
import { resizeWindow } from "../room";

/** What lies under a dialog and is empty, over it, or says something beside it: the scrim, the bar of a lost connection, a toast, and what is announced. */
const BESIDE = "#scrim, #lost, #toast, [role=status], [role=alert]";

/** The annotations are a dialog in the phone layout alone. */
const SHEET = "annotations-drawer";

/** Opens the dialog `id` in the web view of `visit`. */
async function opens(visit: Visit, id: string): Promise<void> {
  if (id === SHEET) {
    await visit.page.locator("#terminal textarea").focus();
    await visit.page.keyboard.press("Control+e");
    await expect(visit.page.locator(`#${SHEET}`)).toHaveRole("dialog");
  } else {
    await reaches(visit, id);
  }
}

/** The dialog that has the keyboard, if one has. */
function within(page: Page): Promise<string | undefined> {
  return page.evaluate(() => document.activeElement?.closest("[role=dialog]")?.id);
}

/** What a user of `page` can press on somewhere that is no part of the dialog `id`, nor of what lies beside it. */
function pressable(page: Page, id: string): Promise<string[]> {
  return page.evaluate(
    ([allowed]) => {
      const others = new Set<string>();
      for (let x = 2; x < innerWidth; x += 12) {
        for (let y = 2; y < innerHeight; y += 12) {
          const at = document.elementFromPoint(x, y);
          if (at && !at.closest(allowed)) {
            others.add(at.closest("[id]")?.id ?? at.localName);
          }
        }
      }
      return [...others];
    },
    [`#${id}, ${BESIDE}`],
  );
}

/** What Chromium gives assistive technology of `page` that is no part of the dialog `id`, nor of what lies beside it. */
async function exposed(page: Page, id: string): Promise<string[]> {
  const session = await page.context().newCDPSession(page);
  const { nodes } = await session.send("Accessibility.getFullAXTree");
  const others: string[] = [];
  let inside = 0;
  for (const { ignored, role, backendDOMNodeId } of nodes) {
    // The document, and what only holds the dialog.
    if (ignored || backendDOMNodeId === undefined || role?.value === "RootWebArea") {
      continue;
    }
    const { object } = await session.send("DOM.resolveNode", { backendNodeId: backendDOMNodeId });
    const { result } = await session.send("Runtime.callFunctionOn", {
      objectId: object.objectId,
      functionDeclaration: `function (id, beside) {
        // A field has parts of the browser's own in it.
        const root = this.getRootNode();
        const at = root instanceof ShadowRoot ? root.host : this instanceof Element ? this : this.parentElement;
        const dialog = document.getElementById(id);
        return at.contains(dialog) && at !== dialog ? "around" : dialog.contains(at) ? "inside" : at.closest(beside) ? "beside" : at.outerHTML.slice(0, 80);
      }`,
      arguments: [{ value: id }, { value: BESIDE }],
      returnByValue: true,
    });
    inside += Number(result.value === "inside");
    if (!["around", "inside", "beside"].includes(result.value)) {
      others.push(`${role?.value}: ${result.value}`);
    }
  }
  await session.detach();
  // The dialog itself is there for it.
  expect(inside).toBeGreaterThan(3);
  return others;
}

/** Holds that Tab, and Shift+Tab, come round to where they began without leaving the dialog `id`. */
async function keeps(page: Page, id: string): Promise<void> {
  const at = () => page.evaluateHandle(() => document.activeElement);
  for (const key of ["Tab", "Shift+Tab"]) {
    // What has the keyboard at first may be no stop of Tab's.
    await page.keyboard.press(key);
    const start = await at();
    let round = 0;
    do {
      await page.keyboard.press(key);
      expect(await within(page), `${key} in ${id}`).toBe(id);
      round += 1;
      expect(round, `${key} comes round in ${id}`).toBeLessThan(120);
    } while (!(await page.evaluate((start) => document.activeElement === start, start)));
  }
}

/** A page on the device called `name`, as a visit of it. */
async function visits(browser: Browser, clocks: Clocks, name: string, rest: Pick<Visit, "web" | "used">): Promise<Visit> {
  const device = DEVICES.find((one) => one.name === name);
  if (!device) {
    throw new Error(`no device is called ${name}`);
  }
  const page = await (await browser.newContext(device.use)).newPage();
  await clocks.joins(page);
  return { page, clocks, device, look: () => Promise.resolve(), ...rest };
}

/** The devices, and the size that has the other layout, in which what opened a dialog is not there any more. */
const SIZES = [
  { name: "computer", other: { width: 390, height: 760 } },
  { name: "tablet", other: undefined },
  { name: "phone", other: undefined },
  { name: "small window", other: { width: 1280, height: 800 } },
];

for (const { name, other } of SIZES) {
  test(`WACC-04: every dialog takes the keyboard, hides the rest of the page and gives the keyboard back: ${name}`, async ({ browser, web, clocks, used }) => {
    const visit = await visits(browser, clocks, name, { web, used });
    const { page, device } = visit;
    const size = device.use.viewport as { width: number; height: number };
    await begins(visit);
    let all = await page.locator("[role=dialog]").evaluateAll((all) => all.map(({ id }) => id));
    // The annotations have the role in the phone layout, where they are opened by themselves below.
    all = all.filter((id) => id !== SHEET);
    expect(Object.keys(DIALOGS).sort()).toEqual(all.sort());
    // The keys are not changed on a touch screen, so nothing asks about them there.
    const there = [...all, ...(device.phone ? [SHEET] : [])].filter((id) => !(device.touch && id === "rebind-panel"));
    for (const id of there) {
      for (const gone of other ? [false, true] : [false]) {
        await test.step(`${id}${gone ? ", whose opener is gone" : ""}`, async () => {
          await page.setViewportSize(size);
          await begins(visit);
          await opens(visit, id);
          await expect(page.locator(`#${id}`)).toHaveAttribute("aria-modal", "true");
          expect(await within(page), id).toBe(id);
          if (!gone) {
            await keeps(page, id);
            expect(await pressable(page, id), id).toEqual([]);
            expect(await exposed(page, id), id).toEqual([]);
          } else if (id === SHEET) {
            // It is a drawer beside the session in the other layout, and no dialog.
            return;
          } else {
            await resizeWindow(page, other?.width ?? 0, other?.height ?? 0);
            expect(await within(page), id).toBe(id);
          }
          // Each Escape closes the one on top, and the one below it has the keyboard then.
          const open = () => page.locator("[role=dialog]:not([hidden])").evaluateAll((open) => open.map(({ id }) => id));
          for (let before = await open(); before.length > 0; ) {
            await page.keyboard.press("Escape");
            const now = await open();
            expect(now.length, `${id}: ${now} open after Escape`).toBeLessThan(before.length);
            if (now.length > 0) {
              expect(now, id).toContain(await within(page));
            }
            before = now;
          }
          // None is left. On a touch screen the row of keys has it, or the session, and no on-screen keyboard comes up by itself.
          const at = await page.evaluate(() => document.activeElement?.closest("#terminal, #key-row")?.id);
          expect(at, id).toBe(device.touch ? "key-row" : "terminal");
        });
      }
    }
  });
}

test("WACC-04: the annotations beside a session in the wide layout are no dialog, and the page stays in use", async ({ browser, web, clocks, used }) => {
  const visit = await visits(browser, clocks, "computer", { web, used });
  const { page } = visit;
  await begins(visit);
  await page.locator("#terminal textarea").focus();
  await page.keyboard.press("Control+e");
  await expect(page.locator("#annotations-name")).toBeFocused();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("region", { name: /^Annotations/ })).toBeVisible();
  await expect(page.locator("#view > [inert]")).toHaveCount(0);
  await page.locator("#terminal textarea").focus();
  await expect(page.locator("#terminal textarea")).toBeFocused();
});
