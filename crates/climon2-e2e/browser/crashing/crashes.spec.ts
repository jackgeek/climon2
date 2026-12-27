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

/** Every process there is, with the process that started it. One that ends meanwhile is left out. */
async function running(): Promise<(Process & { parent: number })[]> {
  const ids = (await readdir("/proc")).filter((name) => /^\d+$/.test(name));
  const read = ids.map(async (id) => {
    try {
      const [stat, command] = await Promise.all(
        ["stat", "cmdline"].map((file) => readFile(`/proc/${id}/${file}`, "utf8")),
      );
      // The name before the last ")" may hold anything. The state and the parent follow it.
      const parent = Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]);
      return [{ id: Number(id), parent, command: command.split("\0").join(" ").trim() }];
    } catch (error) {
      if (["ENOENT", "ESRCH"].includes((error as NodeJS.ErrnoException).code ?? "")) {
        return [];
      }
      throw error;
    }
  });
  return (await Promise.all(read)).flat();
}

/**
 * The process `id` and all that it started, itself first. Each process names
 * its parent. The other way round, a process lists what each of its threads
 * started, and a thread that ends as the list is read takes its part along.
 */
async function family(id: number): Promise<Process[]> {
  const all = await running();
  const under = (parent: number): Process[] =>
    all.filter((one) => one.parent === parent).flatMap((one) => [one, ...under(one.id)]);
  return [...all.filter((one) => one.id === id), ...under(id)];
}

/** The browser's own process. WebKit's is started by a script. */
const BROWSER = /^\S*(chrome-headless-shell|firefox|MiniBrowser) /;
/** The processes that show pages. */
const PAGES = /--type=renderer|-contentproc .* tab$|WPEWebProcess/;

/** Sends the signal `name` to those of `all` that `which` picks. */
function signal(all: Process[], which: (all: Process[]) => Process[], name: NodeJS.Signals): void {
  const processes = which(all);
  expect(processes, `the browser's processes are ${JSON.stringify(all)}`).not.toEqual([]);
  for (const { id } of processes) {
    process.kill(id, name);
  }
}

/** Ends `crashes`'s browser with the signal `name`. */
async function endBrowser(crashes: Crashes, name: NodeJS.Signals): Promise<void> {
  const all = await family(crashes.process);
  signal(all, (all) => all.filter(({ command }) => BROWSER.test(command)).slice(0, 1), name);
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
  signal(all, (all) => all.filter(({ command }) => PAGES.test(command)), "SIGKILL");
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
  await expect(page).toHaveTitle("🔗 climon2");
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
