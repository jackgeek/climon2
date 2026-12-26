// The harness's own tests (#1334): each browser starts and shows the page
// that the packaged web monitor serves, and time passes only when a test
// says so. `@all` runs a test in every browser (playwright.config.ts).
import { START, expect, test } from "../harness";

const DAY = 24 * 60 * 60 * 1000;

/**
 * The two features that the page's permissions policy denies and that
 * Chromium has on Windows and macOS and not on Linux, where these tests
 * run. It says so in the console, once for each, in the policy's order.
 * Nothing else may be written there.
 */
const NOT_IN_CHROMIUM_ON_LINUX = ["bluetooth", "web-share"].map(
  (feature) => `Error with Permissions-Policy header: Unrecognized feature: '${feature}'.`,
);

test("the browser loads the document and its script draws the pairing page @all", async ({
  page,
  web,
  browserName,
}) => {
  const failures: string[] = [];
  page.on("pageerror", (error) => failures.push(`${error}`));
  page.on("console", (message) => failures.push(message.text()));
  page.on("requestfailed", (request) => failures.push(request.url()));
  page.on("response", (response) => {
    if (!response.ok()) {
      failures.push(`${response.status()} ${response.url()}`);
    }
  });

  const response = await page.goto(web.address);

  expect(response?.status()).toBe(200);
  await expect(page).toHaveTitle("🔗 climon2");
  await expect(page.locator("html")).toHaveAttribute("data-build", /^[0-9a-f]{16}$/);
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  expect(failures).toEqual(browserName === "chromium" ? NOT_IN_CHROMIUM_ON_LINUX : []);
});

test("a timer of the page fires at its time and not before @all", async ({ page, web, clocks }) => {
  await page.goto(web.address);
  await page.evaluate(() => {
    setTimeout(() => {
      document.title = `fired at ${Date.now()}`;
    }, 15_000);
  });

  await clocks.advance(14_999);
  await expect(page).toHaveTitle("🔗 climon2");
  expect(await page.evaluate(() => Date.now())).toBe(START + 14_999);

  await clocks.advance(1);
  await expect(page).toHaveTitle(`fired at ${START + 15_000}`);
});

test("the web monitor's clock moves with the page's", async ({ page, web, clocks }) => {
  await page.goto(web.address);

  await clocks.advance(DAY - 1);
  expect(await web.log()).not.toContain("still running");

  await clocks.advance(1);
  expect(await web.log()).toContain("still running");
  expect(await page.evaluate(() => Date.now())).toBe(START + DAY);
});
