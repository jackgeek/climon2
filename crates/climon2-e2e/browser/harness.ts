// What a page test gets besides Playwright's own `page`: a web monitor of its
// own, and the clocks of both, which stand still until the test moves them.
// Every test ends with the two blanket checks (blanket.ts), and one that
// fails keeps what its web monitor printed, its connections and how its pages
// stood (kept.ts).
import { type Page, test as base, expect } from "@playwright/test";
import { Requests, Used, found } from "./blanket";
import { Crashes } from "./crashes";
import { Exchanges } from "./exchanged";
import { keep } from "./kept";
import { listens } from "./toast";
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
  private readonly pages: Page[];

  constructor(
    page: Page,
    private readonly web: WebMonitor,
  ) {
    this.pages = [page];
    listens(page);
  }

  /**
   * Stops the clock of `page` too, which is of another browser and has
   * loaded nothing yet, where the others stand, and moves it with them.
   */
  async joins(page: Page): Promise<void> {
    await page.clock.pauseAt(START + this.passed);
    this.pages.push(page);
    listens(page);
  }

  /**
   * Lets `millis` pass on both clocks: first on the web monitor's, then on
   * each page's. Returns once each has done what was due by then.
   */
  async advance(millis: number): Promise<void> {
    this.passed += millis;
    await this.web.moveClock(this.passed);
    await Promise.all(this.pages.map((page) => page.clock.runFor(millis)));
  }
}

/** What a scenario gets. */
interface Fixtures {
  /**
   * The public addresses the scenario's web monitor lists, as the
   * `web.addresses` setting names them. None, unless a file's `test.use`
   * says otherwise.
   */
  addresses: string[];
  /**
   * More lines of the web monitor's `config.toml`, each a setting by its
   * whole path. None, unless a file's `test.use` says otherwise.
   */
  settings: string[];
  /**
   * The public addresses that the web monitor's transport reports. None,
   * unless a file's `test.extend` says otherwise.
   */
  reported: string[];
  /** Whether the web monitor's home has yet to show the first-run hint. It has shown it, unless a file's `test.use` says otherwise. */
  introduces: boolean;
  /**
   * Whether the scenario has programs installed for it alone, which it may
   * upgrade. No, unless a file's `test.use` says otherwise.
   */
  installation: boolean;
  web: WebMonitor;
  /** What each page and the web monitor sent each other, heard from the start for the record of a failure. */
  exchanged: Exchanges;
  clocks: Clocks;
  /** What the scenario used that must be nowhere it may not be. */
  used: Used;
  /**
   * The hosts, each with its port, of the hostile sites that the scenario
   * sends its browser to on purpose: sites of the impostor stand-in. A
   * request to one of them is that site's own, and left the page for no
   * other address. A scenario adds each as it starts the site.
   */
  sites: string[];
  blanket: undefined;
  crash: undefined;
}

/** What the tests get that one worker runs, one after the other in one browser. */
interface Shared {
  crashes: Crashes;
}

/**
 * The tests whose every scenario ends with the two blanket checks, and
 * `judge` given what they found.
 */
function scenarios(judge: (faults: string[]) => void) {
  return base.extend<Fixtures, Shared>({
    crashes: [
      async ({ browser }, use) => {
        await use(new Crashes(browser));
      },
      { scope: "worker" },
    ],
    // The first of the test's fixtures, so that it ends after all others: the
    // browser may crash in any of them. Its error stands beside the first.
    crash: [
      async ({ crashes }, use, info) => {
        crashes.begin();
        await use(undefined);
        const crash = info.errors.length > 0 && (await crashes.found());
        if (crash) {
          throw new Error(crash);
        }
      },
      { auto: true },
    ],
    addresses: [[], { option: true }],
    settings: [[], { option: true }],
    reported: [[], { option: true }],
    introduces: [false, { option: true }],
    installation: [false, { option: true }],
    web: async ({ browser, addresses, settings, reported, introduces, installation, exchanged, used }, use, info) => {
      const web = await WebMonitor.start(addresses, settings, reported, introduces, installation);
      await use(web);
      try {
        // It still runs, unless the blanket checks stopped it.
        if (info.errors.length > 0) {
          await keep(web, browser, exchanged, used, info);
        }
      } finally {
        await web.stop();
      }
      await web.remove();
    },
    exchanged: async ({ browser }, use) => {
      const exchanged = new Exchanges(browser);
      await use(exchanged);
      exchanged.ends();
    },
    // Every test's clocks are stopped, whether or not it moves them.
    clocks: [
      async ({ page, web }, use) => {
        await page.clock.pauseAt(START);
        await use(new Clocks(page, web));
      },
      { auto: true },
    ],
    used: async ({}, use) => {
      await use(new Used());
    },
    sites: async ({}, use) => {
      await use([]);
    },
    // Every scenario ends with the blanket checks, whether or not it asks
    // for them. One that has already failed is not checked.
    blanket: [
      async ({ context, web, used, sites }, use, info) => {
        const requests = new Requests(context);
        await use(undefined);
        if (info.errors.length === 0) {
          judge(await found(context, web, used, requests, sites));
        }
      },
      { auto: true },
    ],
  });
}

/** What every Page scenario is written with. */
export const test = scenarios((faults) => {
  if (faults.length > 0) {
    throw new Error(`The blanket checks failed: ${faults.join("; ")}`);
  }
});

/**
 * For the tests of the blanket checks themselves, and no scenario: a test
 * that leaves something where it may not be, and passes only when the
 * checks find exactly that, saying `fault`.
 */
export function planted(fault: string) {
  return scenarios((faults) => {
    expect(faults).toEqual([expect.stringContaining(fault)]);
  });
}
