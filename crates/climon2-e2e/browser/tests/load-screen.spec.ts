// What the document shows by itself (#1348): the load screen, the text that
// stays when the script does not start, and the manifest (WUI-10).
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "../harness";

const SCRIPT = /\/assets\/main\.[0-9a-f]+\.js$/;

/**
 * The load screen at `millis` after it was first drawn. Its fade is the
 * stylesheet's, which runs on no clock of the page's script, so the test
 * holds it still and sets the moment itself.
 */
function at(screen: Locator, millis: number) {
  return screen.evaluate((element, millis) => {
    const animations = element.getAnimations();
    for (const animation of animations) {
      animation.pause();
      animation.currentTime = millis;
    }
    const { opacity, visibility } = getComputedStyle(element);
    const [right, bottom] = [window.innerWidth - 1, window.innerHeight - 1];
    const points = [
      [0, 0],
      [right, 0],
      [0, bottom],
      [right, bottom],
      [right / 2, bottom / 2],
    ];
    const hit = () => points.filter(([x, y]) => element.contains(document.elementFromPoint(x, y))).length;
    const clicked = hit();
    // What lies on top is only found where it takes the pointer.
    (element as HTMLElement).style.pointerEvents = "auto";
    const covered = hit();
    (element as HTMLElement).style.pointerEvents = "";
    return {
      animations: animations.length,
      opacity: Number(opacity),
      visible: visibility === "visible",
      covered,
      clicked,
    };
  }, millis);
}

/** Checks that the load screen holds for a second, fades and is gone. */
async function holdsAndFades(page: Page): Promise<void> {
  const screen = page.locator("#load-screen");
  const whole = { animations: 1, opacity: 1, visible: true, covered: 5, clicked: 0 };
  expect(await at(screen, 0)).toEqual(whole);
  expect(await at(screen, 1_000)).toEqual(whole);
  const fading = await at(screen, 1_300);
  expect(fading).toEqual({ ...whole, opacity: fading.opacity });
  expect(fading.opacity).toBeGreaterThan(0);
  expect(fading.opacity).toBeLessThan(1);
  expect((await at(screen, 1_599)).visible).toBe(true);
  expect(await at(screen, 1_600)).toEqual({
    animations: 1,
    opacity: 0,
    visible: false,
    covered: 0,
    clicked: 0,
  });
}

/** Checks that the document says that climon2 could not start, and what to do. */
async function saysItCouldNotStart(page: Page): Promise<void> {
  await expect(
    page.getByRole("heading", { name: "climon2 could not start in this browser." }),
  ).toBeVisible();
  await expect(
    page.getByText("Clear this site's data in the browser's settings, then reload this page."),
  ).toBeVisible();
  await expect(page.locator("#pairing")).toBeHidden();
}

test("WUI-10 the load screen shows before any script runs, holds for a second and fades", async ({
  page,
  web,
}) => {
  let release = () => {};
  const released = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route(SCRIPT, async (route) => {
    await released;
    await route.continue();
  });
  const asked = page.waitForRequest(SCRIPT);
  await page.goto(web.address, { waitUntil: "commit" });
  await asked;

  // The logo, whole and centred on black.
  const logo = page.locator("#load-screen img");
  await expect
    .poll(() => logo.evaluate((image: HTMLImageElement) => image.complete && image.naturalWidth))
    .toBe(640);
  await expect(page.locator("#load-screen")).toHaveCSS("background-color", "rgb(0, 0, 0)");
  const off = await logo.evaluate((image) => {
    const { left, right, top, bottom } = image.getBoundingClientRect();
    return [(left + right - window.innerWidth) / 2, (top + bottom - window.innerHeight) / 2];
  });
  expect(Math.abs(off[0])).toBeLessThanOrEqual(1);
  expect(Math.abs(off[1])).toBeLessThanOrEqual(1);

  // It comes and goes with no script, and the document's text is under it.
  await holdsAndFades(page);
  await saysItCouldNotStart(page);

  // The script takes the text away when it starts.
  release();
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  await expect(page.getByText("could not start")).toHaveCount(0);
});

test("WUI-10 with no script the document says that climon2 could not start and what to do", async ({
  page,
  web,
}) => {
  await page.route(SCRIPT, (route) => route.fulfill({ status: 404 }));
  await page.goto(web.address);

  await holdsAndFades(page);
  await saysItCouldNotStart(page);
});

// A browser that is slow to end the fade still has the load screen there,
// unseen (#2287).
test("WUI-10 a click goes to the page under the load screen, also when its fade does not end @all", async ({
  page,
  web,
}) => {
  await page.goto(web.address);
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  for (const millis of [0, 1_599]) {
    expect(await at(page.locator("#load-screen"), millis)).toMatchObject({
      visible: true,
      covered: 5,
      clicked: 0,
    });
  }
});

test("WUI-10 the browser reads the agreed name, display and icons from the manifest", async ({
  page,
  context,
  web,
}) => {
  await page.goto(web.address);

  const devtools = await context.newCDPSession(page);
  const { url, errors, data } = await devtools.send("Page.getAppManifest");
  expect(url).toBe(`${web.address}manifest.webmanifest`);
  expect(errors).toEqual([]);
  const { icons, ...manifest } = JSON.parse(data as string);
  const DARK = "#14161b";
  expect(manifest).toEqual({
    name: "climon2",
    short_name: "climon2",
    start_url: "/",
    scope: "/",
    display: "standalone",
    background_color: DARK,
    theme_color: DARK,
  });

  // One design at two sizes, and as the icon a system cuts to its own shape.
  const png = { type: "image/png" };
  const [small, large] = [icons[0].src, icons[1].src];
  expect(icons).toEqual([
    { ...png, src: small, sizes: "192x192" },
    { ...png, src: large, sizes: "512x512" },
    { ...png, src: large, sizes: "512x512", purpose: "maskable" },
  ]);
  const sizes = await page.evaluate(
    (sources) =>
      Promise.all(
        sources.map(async (source) => {
          const image = new Image();
          image.src = source;
          await image.decode();
          return [image.naturalWidth, image.naturalHeight];
        }),
      ),
    [small, large] as string[],
  );
  expect(sizes).toEqual([
    [192, 192],
    [512, 512],
  ]);
});
