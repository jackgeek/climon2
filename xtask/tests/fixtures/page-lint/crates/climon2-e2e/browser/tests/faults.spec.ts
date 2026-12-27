// A Page test with every fault of real time. The comment at the end of a line
// names the faults the gate must find there; a line without one has none.
import { setTimeout as pause } from "node:timers/promises"; // fault: sleep
import base, { type Page, test as real } from "@playwright/test"; // fault: real-page real-page
import * as all from "@playwright/test"; // fault: real-page
import { test as own } from "./own"; // fault: real-page
import { expect, test } from "../harness";

const LIMIT = 100;

test("sleeps", async ({ page }) => {
  await page.waitForTimeout(100); // fault: playwright/no-wait-for-timeout sleep
  await page.context().pages()[0].waitForTimeout(100); // fault: sleep
  await new Promise((resolve) => setTimeout(resolve, 100)); // fault: sleep
  setInterval(() => {}, 100); // fault: sleep
  globalThis.setTimeout(() => {}, 100); // fault: sleep
  const later = setTimeout; // fault: sleep
  await page.goto("/", { waitUntil: "networkidle" }); // fault: playwright/no-networkidle
});

test("reads the real clock", async ({ page }) => {
  Date.now(); // fault: real-clock
  new Date(); // fault: real-clock
  Date(); // fault: real-clock
  performance.now(); // fault: real-clock
  globalThis.performance.now(); // fault: real-clock
  process.hrtime.bigint(); // fault: real-clock
  // An argument is worked out here, not in the page.
  await page.evaluate((now) => now, Date.now()); // fault: real-clock
});

test("chooses a limit", async ({ page }, info) => {
  await page.click("a", { timeout: LIMIT }); // fault: chosen-limit
  await page.click("a", { "timeout": 300_000 }); // fault: chosen-limit
  await expect(page).toHaveTitle("a", { timeout: LIMIT }); // fault: chosen-limit
  expect.configure({ timeout: LIMIT }); // fault: chosen-limit
  test.use({ actionTimeout: LIMIT }); // fault: chosen-limit
  test.setTimeout(LIMIT); // fault: chosen-limit
  info.setTimeout(LIMIT); // fault: chosen-limit
  page.setDefaultTimeout(LIMIT); // fault: chosen-limit
  page.setDefaultNavigationTimeout(LIMIT); // fault: chosen-limit
  test.slow(); // fault: playwright/no-slowed-test
});

test("lets the page's clock run", async ({ page }) => {
  await page.clock.install(); // fault: real-page
  await page.clock.resume(); // fault: real-page
});

test("goes offline while a connection is open", async ({ page, context }) => {
  await context.setOffline(true); // fault: offline-first
  await page.context().setOffline(true); // fault: offline-first
  for (const offline of [true, false]) {
    await context.setOffline(offline); // fault: offline-first
  }
  await context.setOffline(false);
});

test("a comment turns no rule off", async () => {
  // eslint-disable-next-line -- fault: eslint
  Date.now(); // fault: real-clock
});

test("keeps to the clocks it owns", async ({ page, clocks }) => {
  await page.evaluate(() => {
    setTimeout(() => {
      document.title = `${Date.now()} ${new Date()} ${performance.now()}`;
    }, 100);
  });
  await clocks.advance(100);
  await expect(page).toHaveTitle(`${new Date(100)} ${Date.UTC(2030)}`);
});
