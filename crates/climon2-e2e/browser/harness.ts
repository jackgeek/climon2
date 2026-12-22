// What a page test gets besides Playwright's own `page`: a web monitor of its
// own, and the clocks of both, which stand still until the test moves them.
import { type Page, test as base } from "@playwright/test";
import { WebMonitor } from "./web-monitor";

export { expect } from "@playwright/test";

/** What the page's clock reads when it starts, and until the test moves it. */
export const START = Date.UTC(2030, 0, 1, 12);

/**
 * The page's clock and the web monitor's, moved together. The page's is
 * moved from outside by Playwright, so the page is the one that ships: its
 * `Date`, its timers and its animation frames run only as `advance` says.
 * The web monitor's is moved by the hook of its test build.
 */
export class Clocks {
  private passed = 0;

  constructor(
    private readonly page: Page,
    private readonly web: WebMonitor,
  ) {}

  /**
   * Lets `millis` pass on both clocks: first on the web monitor's, then on
   * the page's. Returns once each has done what was due by then.
   */
  async advance(millis: number): Promise<void> {
    this.passed += millis;
    await this.web.moveClock(this.passed);
    await this.page.clock.runFor(millis);
  }
}

export const test = base.extend<{ web: WebMonitor; clocks: Clocks }>({
  web: async ({}, use) => {
    const web = await WebMonitor.start();
    await use(web);
    await web.stop();
  },
  // Every test's clocks are stopped, whether or not it moves them.
  clocks: [
    async ({ page, web }, use) => {
      await page.clock.pauseAt(START);
      await use(new Clocks(page, web));
    },
    { auto: true },
  ],
});
