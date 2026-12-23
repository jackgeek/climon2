import { test } from "@playwright/test";

test("a page test's types are checked, with what it runs in the page", async ({ page }) => {
  await page.goto(1); // fault: TS2345
  await page.evaluate(() => document.titel); // fault: TS2551
});
