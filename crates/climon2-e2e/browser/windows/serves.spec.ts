// The packaged web monitor serves its page on Windows (#1433). #1441 puts the
// Windows set of the Page layer beside this one test
// (docs/for-humans/behaviour/web-monitor/acceptance.md, "Windows").
import { type ChildProcessByStdio, spawn } from "node:child_process";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Readable } from "node:stream";
import { expect, test } from "@playwright/test";
import { contents, freePort, waitFor } from "../web-monitor";

/** The launcher, which waits for the web monitor that it started. */
type Launcher = ChildProcessByStdio<null, Readable, Readable>;

/** Waits until `launcher` says that the web monitor serves. One that ends first is a failure that says what it printed. */
function serving(launcher: Launcher): Promise<void> {
  let printed = "";
  return new Promise((resolve, reject) => {
    const heard = (text: Buffer) => {
      printed += text.toString();
      if (printed.includes("Press Ctrl+C to stop.")) {
        resolve();
      }
    };
    launcher.stdout.on("data", heard);
    launcher.stderr.on("data", heard);
    launcher.once("error", reject);
    launcher.once("close", (status) => {
      reject(new Error(`c2 web ended with ${status}: ${printed}`));
    });
  });
}

/** Ends the web monitor of the climon2 home `home`, and waits until its launcher has ended too. */
async function ended(home: string, launcher: Launcher): Promise<void> {
  const state = await contents(join(home, "web", "state.json"));
  if (state !== undefined) {
    process.kill((JSON.parse(state) as { pid: number }).pid);
  }
  await waitFor("the launcher to end", async () => launcher.exitCode ?? undefined);
}

test("the packaged web monitor serves its page to Chromium on Windows", async ({ page }) => {
  const programs = process.env.CLIMON2_PAGE_PROGRAMS;
  if (!programs) {
    throw new Error("CLIMON2_PAGE_PROGRAMS is not set: run these tests with cargo xtask page-smoke");
  }
  const folder = await mkdtemp(join(tmpdir(), "c2w-"));
  try {
    const [home, local] = [join(folder, "home"), join(folder, "local")];
    await mkdir(local);
    const port = await freePort();
    const env = { ...process.env, CLIMON2_HOME: home, LOCALAPPDATA: local };
    const launcher = spawn(join(programs, "c2.exe"), ["web", "--port", `${port}`], {
      env,
      stdio: ["ignore", "pipe", "pipe"],
      windowsHide: true,
    });
    try {
      await serving(launcher);
      const wrong: string[] = [];
      page.on("pageerror", (error) => wrong.push(error.message));
      page.on("requestfailed", (request) => wrong.push(request.url()));
      const answer = await page.goto(`http://localhost:${port}/`);
      expect(answer?.status()).toBe(200);
      // The page's script ran: it is what shows this to a browser that is not paired.
      await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
      expect(wrong).toEqual([]);
    } finally {
      await ended(home, launcher);
    }
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
});
