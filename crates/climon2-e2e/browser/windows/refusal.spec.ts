// What `c2 web` does on Windows until #1433 builds the web monitor there: it
// says that it cannot start, and no browser finds a page. #1433 makes this
// test fail, and #1441 puts the Windows set of the Page layer in its place
// (docs/for-humans/behaviour/web-monitor/acceptance.md, "Windows").
import { spawn } from "node:child_process";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { freePort } from "../web-monitor";

/** What a command that ended said, and its status. */
interface Ended {
  status: number | null;
  printed: string;
}

/** Runs `program` to its end. One that prints a line on stdout has started, which is a failure. */
function ended(program: string, args: string[], env: NodeJS.ProcessEnv): Promise<Ended> {
  return new Promise((resolve, reject) => {
    const child = spawn(program, args, { env, stdio: ["ignore", "pipe", "pipe"] });
    let printed = "";
    child.stderr.on("data", (text) => {
      printed += text;
    });
    child.stdout.on("data", (text) => {
      child.kill();
      reject(new Error(`c2 web runs here now: replace this test by the Windows set (#1441). It said: ${text}`));
    });
    child.once("error", reject);
    child.once("close", (status) => resolve({ status, printed }));
  });
}

test("c2 web says that it cannot start on Windows, and Chromium finds no page", async ({ page }) => {
  const programs = process.env.CLIMON2_PAGE_PROGRAMS;
  if (!programs) {
    throw new Error("CLIMON2_PAGE_PROGRAMS is not set: run these tests with cargo xtask page-smoke");
  }
  const folder = await mkdtemp(join(tmpdir(), "c2w-"));
  try {
    const local = join(folder, "local");
    await mkdir(local);
    const port = await freePort();
    const env = { ...process.env, CLIMON2_HOME: join(folder, "home"), LOCALAPPDATA: local };
    const { status, printed } = await ended(join(programs, "c2.exe"), ["web", "--port", `${port}`], env);
    expect(printed).toMatch(/^climon2: error: cannot start the climon2 \S+ web monitor: /);
    expect(status).toBe(125);
    // Chromium itself runs here, and answers for the address.
    await page.setContent("<p>Chromium draws this</p>");
    await expect(page.getByText("Chromium draws this")).toBeVisible();
    await expect(page.goto(`http://localhost:${port}/`)).rejects.toThrow("net::ERR_CONNECTION_REFUSED");
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
});
