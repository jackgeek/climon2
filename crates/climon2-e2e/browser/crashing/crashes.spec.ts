// Tests that fail, each in its own way. They are no page tests: the tests in
// `tests/crashes.spec.ts` run them and read what their failures say.
//
// The signals here leave no core dump and no crash report, whatever the
// system does with those. Each goes to a process of the browser that the
// test itself was given, by its process ID.
import { readFile, readdir } from "node:fs/promises";
import type { Crashes } from "../crashes";
import { expect, test } from "../harness";

/** A process, and the arguments it runs with. */
interface Process {
  id: number;
  command: string;
}

/**
 * The process `id` and all that it started, itself first. A browser also
 * starts processes that soon end: one that is gone by now is left out.
 */
async function family(id: number): Promise<Process[]> {
  try {
    return await living(id);
  } catch (error) {
    if (["ENOENT", "ESRCH"].includes((error as NodeJS.ErrnoException).code ?? "")) {
      return [];
    }
    throw error;
  }
}

async function living(id: number): Promise<Process[]> {
  const command = (await readFile(`/proc/${id}/cmdline`, "utf8")).split("\0").join(" ").trim();
  const threads = await readdir(`/proc/${id}/task`);
  const started = await Promise.all(
    threads.map((thread) => readFile(`/proc/${id}/task/${thread}/children`, "utf8")),
  );
  const children = started.join(" ").split(" ").filter(Boolean).map(Number);
  return [{ id, command }, ...(await Promise.all(children.map(family))).flat()];
}

/** The browser's own process. WebKit's is started by a script. */
const BROWSER = /^\S*(chrome-headless-shell|firefox|MiniBrowser) /;
/** The processes that show pages. */
const PAGES = /--type=renderer|-contentproc .* tab$|WPEWebProcess/;

async function signal(processes: Process[], name: NodeJS.Signals): Promise<void> {
  expect(processes).not.toEqual([]);
  for (const { id } of processes) {
    process.kill(id, name);
  }
}

/** Ends `crashes`'s browser with the signal `name`. */
async function endBrowser(crashes: Crashes, name: NodeJS.Signals): Promise<void> {
  const all = await family(crashes.process);
  await signal(all.filter(({ command }) => BROWSER.test(command)).slice(0, 1), name);
}

for (const name of ["SIGKILL", "SIGTERM"] as const) {
  test(`its browser ends by ${name}`, async ({ page, web, crashes }) => {
    await page.goto(web.address);
    await endBrowser(crashes, name);
    await expect(page.locator("#never")).toBeVisible();
  });
}

test("its browser ends after its last step", async ({ page, web, browser, crashes }) => {
  await page.goto(web.address);
  const gone = new Promise((resolve) => browser.once("disconnected", resolve));
  await endBrowser(crashes, "SIGKILL");
  await gone;
});

/** Ends each process of `crashes`'s browser that shows a page. */
async function endPages(crashes: Crashes): Promise<void> {
  const all = await family(crashes.process);
  await signal(
    all.filter(({ command }) => PAGES.test(command)),
    "SIGKILL",
  );
}

test("its page's process ends", async ({ page, web, crashes }) => {
  await page.goto(web.address);
  await endPages(crashes);
  await expect(page.locator("#never")).toBeVisible();
});

test("it closes its browser and fails", async ({ page, web, browser }) => {
  await page.goto(web.address);
  await browser.close();
  expect("the browser").toBe("closed on purpose");
});

test("it fails for another reason", async ({ page, web }) => {
  await page.goto(web.address);
  await expect(page).toHaveTitle("climon2");
  expect("one thing").toBe("another");
});

// One after the other in one browser.
test.describe("a page crashed in the test before", () => {
  test.describe.configure({ mode: "serial" });

  test("and that one passed", async ({ page, web, crashes }) => {
    await page.goto(web.address);
    const crashed = page.waitForEvent("crash");
    await endPages(crashes);
    await crashed;
    await page.close();
  });

  test("this one fails", async ({ page, web }) => {
    await page.goto(web.address);
    expect("one thing").toBe("another");
  });
});
