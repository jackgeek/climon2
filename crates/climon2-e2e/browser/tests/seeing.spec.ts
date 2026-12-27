// WACC-07 to WACC-10 at the Page layer (#1428): contrast, motion, zoom and
// the size of controls. Every expectation is written from those rows and from
// resolution #1141 (items 26 to 40).
//
// The panels and states are the walks of places.ts, which accessibility.spec.ts
// holds to be all of them. A window that is zoomed to 200% is one with half as
// many CSS pixels, each of which is two of the screen's.
import type { Page } from "@playwright/test";
import { faint, ringed, shown } from "../contrast";
import { drawn } from "../drawn";
import { PREFERENCES, asked, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { told, uncoloured } from "../looks";
import { Touch, middle } from "../phone";
import { DEVICES, DIALOGS, type Device, type Visit, WALKS, begins, on, reaches, selection } from "../places";
import { tiny, unreachable } from "../room-for";
import { lettered, widensText } from "../wider-text";

const touch = { hasTouch: true, isMobile: true };
/** Windows that are zoomed to 200%, and the narrowest that the page is made for. */
const SMALL: Device[] = [
  { name: "wide window at 200%", phone: false, touch: false, use: { viewport: { width: 800, height: 500 }, deviceScaleFactor: 2 } },
  { name: "window at 200% that is narrow by then", phone: true, touch: false, use: { viewport: { width: 640, height: 400 }, deviceScaleFactor: 2 } },
  { name: "phone of 320 pixels", phone: true, touch: true, use: { viewport: { width: 320, height: 640 }, ...touch } },
  { name: "window of 320 pixels", phone: true, touch: false, use: { viewport: { width: 320, height: 640 } } },
];
const [COMPUTER, , PHONE] = DEVICES;

/** The edges that a mouse drags, each with a way by the keyboard. A wider one would lie over the session's cells or over a scroll bar. */
const EDGES = /^#(edge|annotations-edge) /;
/** The fields of `page` whose text is so small that a phone zooms in on one that gets the keyboard. */
const smallFields = (page: Page) =>
  page.locator("input:not([type=checkbox]), textarea").evaluateAll((fields) => fields.filter((field) => field.checkVisibility() && Number.parseFloat(getComputedStyle(field).fontSize) < 16).map((field) => field.id || field.className));

/**
 * Each device, and those with the least room with wider text too: of the wide
 * layout, of a low window and of a narrow one. A window of 320 pixels has all
 * that a phone of that width has but the key row.
 */
const LOOKED: { device: Device; wider: boolean }[] = [
  ...[...DEVICES, ...SMALL].map((device) => ({ device, wider: false })),
  ...SMALL.slice(0, 3).map((device) => ({ device, wider: true })),
];

for (const { device, wider } of LOOKED) {
  test(`WACC-07, WACC-09, WACC-10: in every panel and state all can be told apart, reached and hit: ${device.name}${wider ? ", with wider text" : ""}`, async ({ browser, web, clocks, used }) => {
    const faults = new Set<string>();
    for (const [name, walk] of Object.entries(WALKS)) {
      const page = await on(browser, clocks, device);
      if (wider) {
        await widensText(page);
      }
      const look = async (place: string) => {
        await lettered(page);
        const small = (await tiny(page)).filter((part) => device.touch || !EDGES.test(part));
        // The room of a session is as good as none there, and so is that of what lies over it.
        const none = place === "a window that is too small for a session";
        // An on-screen keyboard can leave it none either, but the page is still heard there.
        const low = place === "an on-screen keyboard that leaves room for the key row alone";
        const gone = none ? [] : (await unreachable(page)).filter((part) => !low || !part.startsWith("live "));
        const zooming = device.phone ? await smallFields(page) : [];
        const keys = await tiny(page, "#key-row button", 40, false);
        for (const [fault, parts] of Object.entries({ "too little contrast": await faint(page), "too small": small, "key too small": keys, "out of reach": gone, "zoomed in on": zooming })) {
          parts.forEach((part) => faults.add(`${place}: ${fault}: ${part}`));
        }
      };
      await test.step(name, () => walk({ page, web, clocks, used, device, look }));
      await page.close();
    }
    expect([...faults]).toEqual([]);
  });
}

test("WACC-09: a confirmation and the pairing's dialog scroll to all that they have in a window that is lower than they are", async ({ browser, web, clocks, used }) => {
  const device: Device = { name: "low window", phone: true, touch: false, use: { viewport: { width: 640, height: 400 } } };
  const page = await on(browser, clocks, device);
  await widensText(page);
  const visit: Visit = { page, web, clocks, used, device, look: () => Promise.resolve() };
  for (const id of ["delete-panel", "forget-panel", "pair-panel"]) {
    await page.setViewportSize({ width: 640, height: 400 });
    await begins(visit);
    await reaches(visit, id);
    await page.setViewportSize({ width: 640, height: 150 });
    await lettered(page);
    expect(await page.locator(`#${id}`).evaluate((panel) => panel.scrollHeight > panel.clientHeight), id).toBe(true);
    expect(await unreachable(page), id).toEqual([]);
  }
  await page.close();
});

test("WACC-10: an edge that a finger drags takes its room from its drawer: a session's first column and last row, and the drawer's buttons, are not under it", async ({ browser, web, clocks, used }) => {
  const [, tablet] = DEVICES;
  const page = await on(browser, clocks, tablet);
  const under = new Set<string>();
  let drawer = false;
  await WALKS.writes({
    page,
    web,
    clocks,
    used,
    device: tablet,
    look: async () => {
      drawer ||= await page.locator("#annotations-edge").isVisible();
      const parts = await page.evaluate(() => {
        const at = (x: number, y: number) => document.elementFromPoint(x, y)?.closest("[id]")?.id;
        const terminal = document.querySelector("#terminal") as HTMLElement;
        const session = terminal.getBoundingClientRect();
        // An edge may lie over the frame round the session, and over no pixel inside that.
        const inside = terminal.clientLeft + 1;
        const points = [at(session.left + inside, session.top + 100), at(session.left + 200, session.bottom - inside)];
        const buttons = [...document.querySelectorAll<HTMLElement>("#sidebar .heading button, #annotations-drawer .title button")].filter((one) => one.checkVisibility());
        const corners = buttons.flatMap((one) => {
          const { left, right, top, bottom } = one.getBoundingClientRect();
          return [at(left + 4, top + 4), at(right - 4, top + 4), at(left + 4, bottom - 4), at(right - 4, bottom - 4)];
        });
        return [...points, ...corners].filter((id) => id?.endsWith("edge")) as string[];
      });
      parts.forEach((part) => under.add(part));
    },
  });
  expect(drawer).toBe(true);
  expect([...under]).toEqual([]);
  await page.close();
});

const COLOURS = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"].flatMap((name) => [name, `bright-${name}`]);
/** A session in each colour, and one with none. */
const COLOURED = [...COLOURS, null].map((colour, order) => row(`${order + 1}`, { name: colour ?? "plain", title: "the title", colour, order, state: "running", status: "Running", letter: "R" }));

for (const device of [COMPUTER, PHONE]) {
  test(`WACC-07: a session of each of the sixteen colours can be read and told, stale too: ${device.name}`, async ({ browser, web, clocks, used }) => {
    const page = await on(browser, clocks, device);
    const visit: Visit = { page, web, clocks, used, device, look: () => Promise.resolve() };
    const holds = async (where: string) => expect(await faint(page), where).toEqual([]);
    for (const stale of [false, true]) {
      for (const [at, name] of [...COLOURS, "none"].entries()) {
        const where = `${name}${stale ? ", stale" : ""}`;
        await begins(visit, [sessions(COLOURED), selection("live", "controlling", { session: `${at + 1}` })]);
        if (stale) {
          await page.evaluate(() => ends());
          await expect(page.locator("#view")).toHaveClass(/stale/);
        }
        await holds(where);
        if (device.phone) {
          // The band is told from the strip, and is under all that the strip says.
          const strip = await page.evaluate(() => {
            const strip = document.getElementById("strip") as HTMLElement;
            const { ratio, read, drawn } = contrast;
            const band = getComputedStyle(strip, "::after");
            const texts = [...strip.querySelectorAll("bdi")].filter((text) => text.checkVisibility()).map((text) => text.getBoundingClientRect().bottom);
            const room = strip.getBoundingClientRect().bottom - Number.parseFloat(band.height);
            return { ratio: ratio(...drawn(read(band.backgroundColor), strip)), texts: texts.length, over: texts.filter((bottom) => bottom > room).length };
          });
          if (name !== "none") {
            expect(strip.ratio, where).toBeGreaterThanOrEqual(3);
          }
          expect(strip.texts, where).toBeGreaterThan(1);
          expect(strip.over, where).toBe(0);
        } else if (name !== "none") {
          // The frame round the session is told from the page beside it and from the session.
          const ratio = await page.evaluate(() => {
            const terminal = document.getElementById("terminal") as HTMLElement;
            const { ratio, read, drawn } = contrast;
            return ratio(...drawn(read(getComputedStyle(terminal).borderTopColor), terminal));
          });
          expect(ratio, where).toBeGreaterThanOrEqual(3);
        }
        await reaches(visit, "list");
        await holds(`${where}, in the list`);
        await page.keyboard.press("Escape");
        if (!device.phone) {
          await page.locator("#collapse").click();
          await expect(page.locator("#sidebar")).toHaveClass(/collapsed/);
          await holds(`${where}, collapsed`);
        }
      }
    }
  });

  test(`WACC-07: the bar's flash can be read on its way, and so can it with less motion: ${device.name}`, async ({ browser, web, clocks, used }) => {
    const page = await on(browser, clocks, device);
    await begins({ page, web, clocks, used, device, look: () => Promise.resolve() });
    await page.evaluate(() => ends());
    await page.locator("#terminal textarea").focus();
    await page.keyboard.press("k");
    const bar = page.locator("#lost");
    await expect(bar).toHaveClass("flash");
    const grounds = new Set<string>();
    for (let time = 0; time < 600; time += 30) {
      await bar.evaluate((bar, time) => {
        for (const flash of bar.getAnimations()) {
          flash.pause();
          flash.currentTime = time;
        }
      }, time);
      expect(await faint(page), `${time} ms`).toEqual([]);
      grounds.add(await bar.evaluate((bar) => getComputedStyle(bar).backgroundColor));
    }
    expect(grounds.size).toBeGreaterThan(10);
  });

  test(`WACC-07: what has the keyboard has a ring that can be seen: ${device.name}`, async ({ browser, web, clocks, used }) => {
    const page = await on(browser, clocks, device);
    const visit: Visit = { page, web, clocks, used, device, look: () => Promise.resolve() };
    const goes = async (where: string) => {
      const reached = new Set<string>();
      for (let presses = 0; presses < 40; presses += 1) {
        await page.keyboard.press("Tab");
        const { part, ratio, least } = await ringed(page);
        reached.add(part);
        expect(ratio, `${where}: ${part}`).toBeGreaterThanOrEqual(least);
      }
      expect(reached.size, where).toBeGreaterThan(1);
    };
    await begins(visit);
    if (device.phone) {
      // A modifier that is locked has the colour of the ring.
      const key = page.locator('#key-row [data-key="Ctrl"]');
      await key.click();
      await key.click();
      await key.focus();
    } else {
      await page.locator("#sessions button").first().focus();
    }
    await goes("no panel");
    for (const id of Object.keys(DIALOGS)) {
      if (id === "rebind-panel" && device.touch) {
        // The keys are not changed on a touch device.
        continue;
      }
      await begins(visit);
      await reaches(visit, id);
      await goes(id);
    }
  });
}

/** A program's dim text in every pair of its colours: by number, in full colour, in its own colours and reversed. */
const DIM = (() => {
  const inks = ["39", ...Array.from({ length: 16 }, (_, at) => `38;5;${at}`), "38;5;60", "38;2;40;60;80", "38;2;250;250;200"];
  const grounds = ["49", ...Array.from({ length: 16 }, (_, at) => `48;5;${at}`), "48;2;120;120;120"];
  return grounds.map((ground) => inks.map((ink, at) => `\x1b[0;2;${ink};${ground}${at % 5 === 4 ? ";7" : ""}mxy\x1b[0;${ink};${ground}mzw`).join("")).join("\r\n");
})();

/** The contrast of each text of the session that `page` shows, the least first, and how many there are. */
function cells(page: Page): Promise<{ least: number; dim: number }> {
  return page.evaluate(() => {
    const { ratio, read, drawn } = contrast;
    const texts = [...document.querySelectorAll("#terminal .xterm-rows span")].filter((one) => one.textContent?.trim() && !one.matches(".xterm-cursor"));
    const all = texts.map((one) => ratio(...drawn(read(getComputedStyle(one).color), one)));
    return { least: Math.min(...all), dim: texts.filter((one) => one.matches(".xterm-dim")).length };
  });
}

test("WACC-07: Minimum contrast has a program's text, dim too, at 4.5 to 1, at once, until it is turned off", async ({ browser, web, clocks, used }) => {
  const page = await on(browser, clocks, COMPUTER);
  const visit: Visit = { page, web, clocks, used, device: COMPUTER, look: () => Promise.resolve() };
  await begins(visit, [PREFERENCES, { type: "show", restoration: 1, session: "1", columns: 90, rows: 20 }]);
  await page.evaluate((output) => gives(output), DIM);
  await page.clock.runFor(200);
  // The colours are worked out by what `shown` puts into the page.
  await shown(page);
  const plain = await cells(page);
  expect(plain.dim).toBeGreaterThan(200);
  expect(plain.least).toBeLessThan(1.5);

  const turns = async () => {
    await reaches(visit, "settings-panel");
    await page.getByRole("switch", { name: "Minimum contrast" }).click();
    await page.clock.runFor(200);
  };
  await turns();
  expect((await asked(page, "preference_set")).map(({ name, value }) => [name, value])).toEqual([["minimum_contrast", true]]);
  await expect(page.getByRole("switch", { name: "Minimum contrast" })).toBeChecked();
  const more = await cells(page);
  expect(more.dim).toBe(plain.dim);
  expect(more.least).toBeGreaterThanOrEqual(4.5);
  await page.keyboard.press("Escape");

  // What is drawn later, what is selected, and what is stale.
  await page.evaluate(() => gives("\x1b[H\x1b[2;34mlater\x1b[0m"));
  await page.clock.runFor(200);
  await expect(page.locator("#terminal .xterm-rows")).toContainText("later");
  expect((await cells(page)).least).toBeGreaterThanOrEqual(4.5);
  const box = (await page.locator("#terminal .xterm-screen").boundingBox()) as { x: number; y: number; width: number; height: number };
  // From the second cell: the edge of the sidebar lies over half of the first.
  await page.mouse.move(box.x + 10, box.y + 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width - 2, box.y + box.height - 2, { steps: 3 });
  await page.mouse.up();
  await page.clock.runFor(200);
  await expect(page.locator("#terminal .xterm-decoration-top").first()).toBeAttached();
  expect((await cells(page)).least).toBeGreaterThanOrEqual(4.5);
  await page.evaluate(() => ends());
  await expect(page.locator("#view")).toHaveClass(/stale/);
  expect((await cells(page)).least).toBeGreaterThanOrEqual(4.5);

  await begins(visit, [{ ...PREFERENCES, minimum_contrast: true }, { type: "show", restoration: 1, session: "1", columns: 90, rows: 20 }]);
  await page.evaluate((output) => gives(output), DIM);
  await page.clock.runFor(200);
  await shown(page);
  const again = await cells(page);
  expect(again.dim).toBe(plain.dim);
  expect(again.least).toBeGreaterThanOrEqual(4.5);
  await turns();
  expect((await cells(page)).least).toBe(plain.least);
});

/** What moves, fades or blinks in `page` now, or will. */
const moving = (page: Page) =>
  page.evaluate(() =>
    document
      .getAnimations()
      .filter((one) => Number(one.effect?.getComputedTiming().duration) > 0)
      .map((one) => `${(one.effect as KeyframeEffect).target?.id || (one.effect as KeyframeEffect).target?.className}`),
  );

for (const device of [COMPUTER, PHONE]) {
  test(`WACC-08: with less motion nothing slides, fades or blinks in any panel or state: ${device.name}`, async ({ browser, web, clocks, used }) => {
    const still: Device = { ...device, use: { ...device.use, reducedMotion: "reduce" } };
    const faults: string[] = [];
    let flashed = 0;
    for (const [name, walk] of Object.entries(WALKS)) {
      const page = await on(browser, clocks, still);
      const look = async (place: string) => {
        faults.push(...(await moving(page)).map((part) => `${place}: ${part}`));
        if (await page.locator("#lost.flash").count()) {
          flashed += 1;
          await expect(page.locator("#lost")).toHaveCSS("outline", "3px solid rgb(255, 233, 176)");
        }
      };
      await test.step(name, () => walk({ page, web, clocks, used, device: still, look }));
      await page.close();
    }
    expect(faults).toEqual([]);
    expect(flashed).toBe(1);
  });
}

test("WACC-08: with less motion the load screen is there as long, and is then gone at once", async ({ browser, web, clocks }) => {
  for (const reducedMotion of ["no-preference", "reduce"] as const) {
    const page = await on(browser, clocks, { ...COMPUTER, use: { reducedMotion } });
    await page.goto(web.address);
    const at = (time: number) =>
      page.locator("#load-screen").evaluate((screen, time) => {
        const [fade] = screen.getAnimations();
        fade.pause();
        fade.currentTime = time;
        const { opacity, visibility } = getComputedStyle(screen);
        return { opacity: Number(opacity), visibility };
      }, time);
    expect(await at(999)).toEqual({ opacity: 1, visibility: "visible" });
    const then = await at(1300);
    if (reducedMotion === "reduce") {
      expect(await at(1000)).toEqual({ opacity: 0, visibility: "hidden" });
      expect(then).toEqual({ opacity: 0, visibility: "hidden" });
    } else {
      expect(then.opacity).toBeGreaterThan(0);
      expect(then.opacity).toBeLessThan(1);
    }
    await page.close();
  }
});

test("WACC-08: the cursor blinks only when its program asks, and never with less motion, in each of its shapes and on any ground", async ({ browser, web, clocks, used }) => {
  const page = await on(browser, clocks, COMPUTER);
  const visit: Visit = { page, web, clocks, used, device: COMPUTER, look: () => Promise.resolve() };
  await begins(visit, [{ type: "show", restoration: 1, session: "1", columns: 60, rows: 10 }]);
  await page.locator("#terminal textarea").focus();
  const cursor = async (output: string, reducedMotion: "reduce" | "no-preference") => {
    await page.emulateMedia({ reducedMotion });
    await page.evaluate((output) => gives(output), output);
    await page.clock.runFor(200);
    const style = await page.locator("#terminal .xterm-cursor").evaluate((cursor) => {
      const { backgroundColor, color, boxShadow, borderBottomStyle } = getComputedStyle(cursor);
      return { backgroundColor, color, boxShadow, borderBottomStyle };
    });
    return { ...(await drawn(page)).cursor, style };
  };
  // On a cell with colours of its own.
  const text = "\x1b[2J\x1b[H\x1b[38;2;9;9;9;48;2;40;80;40mtext\x1b[1;2H";
  expect((await cursor(text, "no-preference")).blinks).toBe(false);
  for (const [steady, shape] of [[2, "block"], [4, "underline"], [6, "bar"]] as const) {
    const still = await cursor(`${text}\x1b[${steady} q`, "no-preference");
    expect(still).toMatchObject({ shape, blinks: false });
    const asks = `${text}\x1b[${steady - 1} q`;
    expect(await cursor(asks, "no-preference")).toMatchObject({ shape, blinks: true });
    // It is drawn as the one that does not blink.
    expect(await cursor(asks, "reduce")).toEqual(still);
  }
});

test("WACC-09: a phone zooms by two fingers only while its switch in Settings is on, at once", async ({ browser, web, clocks, used }) => {
  const page = await on(browser, clocks, PHONE);
  const visit: Visit = { page, web, clocks, used, device: PHONE, look: () => Promise.resolve() };
  await begins(visit);
  const fingers = await Touch.on(page);
  const scale = () => page.evaluate(() => (window.visualViewport as VisualViewport).scale);
  const zoom = page.getByRole("switch", { name: "Zoom on a phone" });
  const turns = async () => {
    await reaches(visit, "settings-panel");
    await zoom.click();
  };
  await fingers.spreads(await middle(page, "#terminal"));
  expect(await scale()).toBe(1);
  await turns();
  await expect(zoom).toBeChecked();
  const [{ id, name, value }, ...others] = await asked(page, "preference_set");
  expect([name, value, others]).toEqual(["phone_zoom", true, []]);
  await page.keyboard.press("Escape");
  await fingers.spreads(await middle(page, "#terminal"));
  await expect.poll(scale).toBeGreaterThan(1);
  // The web monitor takes it back, as another web view asked it to.
  await tell(page, [{ type: "result", id, error: null }, PREFERENCES]);
  await expect.poll(scale).toBe(1);
});

test("WACC-09: no field of a phone zooms the page as it gets the keyboard, whether or not the page may be zoomed", async ({ browser, web, clocks, used }) => {
  const fields = new Set<string>();
  for (const phone_zoom of [false, true]) {
    for (const walk of [WALKS.list, WALKS.preferences, WALKS.writes, WALKS.links]) {
      const page = await on(browser, clocks, PHONE);
      const look = async () => {
        await tell(page, [{ ...PREFERENCES, phone_zoom }]);
      };
      await begins({ page, web, clocks, used, device: PHONE, look });
      await look();
      await page.locator("#terminal textarea").focus();
      expect(await page.evaluate(() => (window.visualViewport as VisualViewport).scale)).toBe(1);
      await walk({
        page,
        web,
        clocks,
        used,
        device: PHONE,
        look: async (place) => {
          for (const field of await page.locator("input:not([type=checkbox]):visible, textarea:visible").all()) {
            if ((await field.getAttribute("class"))?.includes("xterm") || (await field.evaluate((field) => field.closest("[inert]") !== null || (field as HTMLInputElement).disabled))) {
              continue;
            }
            const before = await page.evaluateHandle(() => document.activeElement as HTMLElement);
            await field.focus();
            fields.add((await field.getAttribute("id")) ?? "");
            expect(await page.evaluate(() => (window.visualViewport as VisualViewport).scale), place).toBe(1);
            await before.evaluate((before) => before.focus());
          }
        },
      });
      await page.close();
    }
  }
  expect([...fields]).toEqual(expect.arrayContaining(["search", "palette-search", "keys-search", "passkey-name", "pair-name", "compose-text", "copy-text", "annotations-name", "annotations-note", "links-address", "links-pin", "links-name"]));
});

test("WACC-10: each modifier of the key row has a mark of its own while it is armed and while it is locked, and says so in its name", async ({ browser, web, clocks, used }) => {
  const page = await on(browser, clocks, PHONE);
  await begins({ page, web, clocks, used, device: PHONE, look: () => Promise.resolve() });
  for (const name of ["Ctrl", "Alt", "Shift"]) {
    const key = page.locator(`#key-row [data-key="${name}"]`);
    const looks = [await uncoloured(key)];
    const names = [await told(key)];
    for (let taps = 0; taps < 2; taps += 1) {
      await key.click();
      looks.push(await uncoloured(key));
      names.push(await told(key));
    }
    expect(new Set(looks).size, name).toBe(3);
    expect(names.map((name) => name.split("\n")[0])).toEqual([name, `${name}, armed`, `${name}, locked`]);
    expect(await faint(page)).toEqual([]);
    expect(await tiny(page, "#key-row button", 40, false)).toEqual([]);
  }
});
