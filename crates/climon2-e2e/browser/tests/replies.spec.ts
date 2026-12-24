// Nothing the emulator would say by itself goes out as input (#1340). The
// session daemon answers what a program asks its terminal, so an answer of
// the page's would come twice, and what a session shows must never type.
// The test hands the page's own script a socket of its own, and on it bytes
// that the web monitor would never let pass.
import { PREFERENCES } from "../fed";
import { expect, test } from "../harness";

declare global {
  /** What the page sent on the test's socket: text, and the input of a binary message. */
  var sent: string[];
}

test("the terminal answers no question, and what is typed still goes out @all", async ({
  page,
  web,
  clocks,
}) => {
  await page.goto(web.address);
  const script = await page.locator("script[type=module]").getAttribute("src");
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  await page.evaluate(async ([script, preferences]) => {
    const { signedIn } = await import(script as string);
    globalThis.sent = [];
    const socket = {
      onmessage: null as ((event: object) => void) | null,
      send: (data: string | Uint8Array) =>
        sent.push(typeof data === "string" ? data : `input ${String.fromCharCode(...data.slice(5))}`),
      close: () => sent.push("closed"),
    };
    signedIn(socket, () => {});
    const says = (message: object) => socket.onmessage?.({ data: JSON.stringify(message) });
    says(preferences as object);
    const selected = { control: "controlling", message: null, older_omitted: false };
    says({ type: "selection", session: "1", view: "live", ...selected });
    says({ type: "show", restoration: 1, session: "1", columns: 60, rows: 10 });
    const questions = [
      // Its attributes, its status and the cursor's place, a mode, a setting.
      ..."\x1b[c \x1b[>c \x1b[=c \x1b[5n \x1b[6n \x1b[?6n \x1b[4$p \x1b[?25$p \x1bP$qm\x1b\\".split(" "),
      // Its colours, its size and its title.
      ...[4, 10, 11, 12].map((colour) => `\x1b]${colour === 4 ? "4;1" : colour};?\x07`),
      ..."\x1b[14t \x1b[16t \x1b[18t \x1b[19t \x1b[21t \x05 \x1bZ".split(" "),
      // The keyboard focus is told, and then it goes and comes.
      "\x1b[?1004h",
    ];
    const bytes = new TextEncoder().encode(`${questions.join("")}\x1b[2J\x1b[Hasked`);
    socket.onmessage?.({ data: bytes.buffer });
  }, [script, PREFERENCES] as const);
  await clocks.advance(100);
  await expect(page.locator("#terminal .xterm-rows")).toContainText("asked");
  const screen = page.locator("#terminal .xterm-screen");
  await screen.click();
  await page.locator("#terminal textarea").blur();
  await screen.click();
  await clocks.advance(100);
  const input = () => page.evaluate(() => sent.filter((one) => !one.startsWith("{")));
  expect(await input()).toEqual([]);
  // The control: what the user types does go out.
  await page.keyboard.type("x");
  expect(await input()).toEqual(["input x"]);
});
