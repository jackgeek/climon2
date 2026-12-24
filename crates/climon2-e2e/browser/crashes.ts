// Whether a test's browser crashed, which Playwright does not say: a test
// whose browser ended by itself fails with "Target page, context or browser
// has been closed", as one does that uses a page it closed itself. The
// harness asks this file at the end of each test that failed.
//
// Playwright tells that a browser is gone, and that a page crashed, but not
// how the browser's process ended. Node does: it announces each process that
// this one starts, on a channel made for that.
import type { ChildProcess } from "node:child_process";
import { once } from "node:events";
import { subscribe } from "node:diagnostics_channel";
import { constants } from "node:os";
import { relative, sep } from "node:path";
import type { Browser, BrowserContext, Page } from "@playwright/test";

/** Every process this one started, the last one last. */
const started: ChildProcess[] = [];
subscribe("child_process", (message) => {
  started.push((message as { process: ChildProcess }).process);
});

/** The folder of the browser that `child` runs, such as `firefox-1586`, if it runs one. */
function build(child: ChildProcess): string | undefined {
  const path = relative(process.env.PLAYWRIGHT_BROWSERS_PATH ?? "", child.spawnfile);
  return path.startsWith("..") ? undefined : path.split(sep)[0];
}

/**
 * How a process ended. WebKit is started by a shell script, and a shell whose
 * command ends by a signal ends with 128 and the signal's number.
 */
function ending({ exitCode, signalCode }: ChildProcess): string {
  if (signalCode) {
    return `with ${signalCode}`;
  }
  const signals = Object.entries(constants.signals);
  const signal = signals.find(([, number]) => number + 128 === exitCode)?.[0];
  return `with status ${exitCode}${signal ? `, which stands for ${signal}` : ""}`;
}

/** What crashed of the browser in which a worker's tests run, one after the other. */
export class Crashes {
  /** The process of the browser that Playwright started. */
  private readonly child: ChildProcess;
  private readonly name: string;
  /** Whether a test closed the browser, which was running until then. */
  private closed = false;
  /** The addresses of the pages that crashed in the test that runs. */
  private pages: string[] = [];

  /** Watches `browser`, the last one that this process started. */
  constructor(private readonly browser: Browser) {
    const child = started.findLast((one) => build(one) !== undefined);
    if (!child) {
      throw new Error("Playwright started its browser in a way that this file does not know");
    }
    this.child = child;
    this.name = `${build(child)} (process ${child.pid})`;
    const close = browser.close.bind(browser);
    browser.close = (options) => {
      this.closed ||= browser.isConnected();
      return close(options);
    };
    browser.on("context", (context: BrowserContext) => {
      context.on("page", (page: Page) => {
        page.on("crash", () => this.pages.push(page.url()));
      });
    });
  }

  /** The ID of the browser's process. */
  get process(): number {
    return this.child.pid as number;
  }

  /** Forgets the pages that crashed in the test before. */
  begin(): void {
    this.pages = [];
  }

  /** What crashed in the test that failed, if anything did. */
  async found(): Promise<string | undefined> {
    if (!this.closed && (this.ended() || !this.browser.isConnected())) {
      // One that is gone has let go of Playwright, as its process ends.
      if (!this.ended()) {
        await once(this.child, "exit");
      }
      return `The browser crashed: ${this.name} ended by itself, ${ending(this.child)}. No test closed it.`;
    }
    if (this.pages.length > 0) {
      return (
        `A page crashed: the process that showed ${this.pages.join(", ")} ended by itself, ` +
        `while its browser, ${this.name}, lived on. Playwright does not say how it ended.`
      );
    }
    return undefined;
  }

  private ended(): boolean {
    return this.child.exitCode !== null || this.child.signalCode !== null;
  }
}
