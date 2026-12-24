// WTERM-06 of the web monitor acceptance documents: a paste of 1 MiB
// arrives whole and one byte more is refused by the page itself, and input
// that the session cannot take is discarded and said, never sent later.
// Each expectation is written here from that row and the page of `paste` in
// the web view protocol.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "../harness";
import { pastes } from "../input-method";
import type { Program } from "../program";
import { draws, shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

const MIB = 1_048_576;

/** `length` bytes of lines that each say which they are, the last filled up. */
function long(length: number): string {
  const line = (number: number) => `${String(number).padStart(7, "0")} abcdefghijklmnop\n`;
  const lines = Array.from({ length: Math.floor(length / line(0).length) }, (_, at) => line(at));
  return lines.join("").padEnd(length, "e");
}

/** The process of the daemon of `program`'s session in the home of `web`. */
async function daemonOf(web: WebMonitor, program: Program): Promise<number> {
  const kept = await readFile(join(web.home, "sessions", `${program.session}.pty`), "utf8");
  return JSON.parse(kept).daemon_pid;
}

test("WTERM-06: 1 MiB is pasted whole, and one byte over is refused before anything is sent @all", async ({ page, web, clocks, used }) => {
  const sent: string[] = [];
  page.on("websocket", (socket) =>
    socket.on("framesent", ({ payload }) => sent.push(String(payload).slice(0, 20))),
  );
  const program = await shown(page, web, clocks, used);
  const said = page.locator("#said");
  await expect(said).toBeHidden();
  const text = long(MIB);
  await pastes(page, `${text}!`);
  await expect(said).toHaveText("Paste not sent: it is over the limit of 1 MiB");
  await expect(said).toBeInViewport({ ratio: 1 });
  // What is typed next is sent, and nothing of the paste was before it.
  await page.keyboard.type("a");
  await program.gets("a");
  const parts = () => sent.filter((message) => message.startsWith('{"type":"pa'));
  expect(parts()).toEqual([]);
  // It says so for as long as a toast stays.
  await clocks.advance(2999);
  await expect(said).toBeVisible();
  await clocks.advance(1);
  await expect(said).toBeHidden();

  await pastes(page, text);
  const all = `a${text.replaceAll("\n", "\r")}`;
  await program.gets(all);
  expect(parts().length).toBeGreaterThan(8);
  await page.keyboard.type("b");
  await program.gets(`${all}b`);
  await expect(said).toBeHidden();
});

test("WTERM-06: input that the session cannot take is discarded and said @all", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  await draws(page, clocks, program, "\x1b[?1003h\x1b[?1006h");
  const said = page.locator("#said");
  const box = await page.locator("#terminal .xterm-screen").boundingBox();
  if (!box) {
    throw new Error("the terminal is not shown");
  }
  // Its daemon is stopped, so the session takes nothing, however fast the machine is.
  const daemon = await daemonOf(web, program);
  process.kill(daemon, "SIGSTOP");
  try {
    // Keys and mouse reports in turn, so that no two are sent as one.
    for (let turn = 0; turn < 200 && (await said.textContent()) === ""; turn += 1) {
      await page.keyboard.type("k");
      await page.mouse.move(box.x + 20 + (turn % 2) * 200, box.y + 50);
    }
    await expect(said).toHaveText("Some input was not sent: the session could not take it");
  } finally {
    process.kill(daemon, "SIGCONT");
  }
  await clocks.advance(3000);
  await expect(said).toBeHidden();
});

test("WTERM-06: a paste that the session does not take is said to be refused @all", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const text = long(90_000);
  const daemon = await daemonOf(web, program);
  process.kill(daemon, "SIGSTOP");
  try {
    // The page has sent all of the first at once, and the session still has
    // to take the rest of it when the second comes.
    await pastes(page, text);
    await pastes(page, "second");
    await expect(page.locator("#said")).toHaveText("Paste not sent: the session takes no paste now");
  } finally {
    process.kill(daemon, "SIGCONT");
  }
  const all = text.replaceAll("\n", "\r");
  await program.gets(all);
  await page.keyboard.type("b");
  await program.gets(`${all}b`);
});
