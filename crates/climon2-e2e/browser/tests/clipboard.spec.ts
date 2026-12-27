// WCLIP-01, WCLIP-06, WCLIP-07 and WCLIP-08 at the Page layer (#1412): the
// command Copy session clipboard, which alone fetches a session's clipboard
// copy and alone writes it to the device's clipboard. Every expectation is
// written from those rows, from resolution #1263 (items 14, 16, 24, 27 and
// 28) and from the web view protocol's pages of `clipboard_pull`, `part` and
// `part_ack`.
//
// In the first test the web monitor, its session and both web views are
// real. The others feed a page what a web monitor would tell it, so that a
// copy comes, fails or is lost at a moment that the test knows. What the web
// monitor does at each of those endings is held at the Web layer
// (`tests/web_clipboard.rs`).
//
// No test writes the clipboard of the computer it runs on: the page's writes
// are kept in the page (`clipboard.ts`), with the turn they began in and
// what the browser was handed. What a device's clipboard holds afterwards is
// not seen here.
import type { Page } from "@playwright/test";
import { Wire, keepsWrites, writes } from "../clipboard";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { remembered, written } from "../memory";
import { signedIn } from "../pairing";
import { shown } from "../shown";
import { listens, toastGoes } from "../toast";
import type { WebMonitor } from "../web-monitor";

const NAME = "Copy session clipboard";
const WRITTEN = "Copied to this device's clipboard";
const REFUSED = "The browser did not allow the copy";
/** Long after a key press or a tap, in ms: longer than a browser takes what the user did for theirs, and less than the silence after which a page asks whether its web monitor is there, which a test's socket does not answer. */
const LATE = 10_000;

const said = (page: Page) => page.locator("#said");
const terminal = (page: Page) => page.getByRole("textbox", { name: "Terminal input" });
const field = (page: Page) => page.getByRole("combobox", { name: "Type a command" });
const entry = (page: Page) => page.locator('[id="command-clipboard.copy"]');

/** Has `page` show the session 1, which has a copy, beside another, on a socket of the test's. The session has the keyboard. */
async function stands(page: Page, web: WebMonitor): Promise<void> {
  const rows = [row("1", { title: "Fixture", copy: { number: 2, size: 22 } }), row("2", { title: "Other" })];
  const selection = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };
  await fed(page, web, [PREFERENCES, sessions(rows), selection]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await terminal(page).focus();
}

/** Opens the palette with the command found, and gives what it says of it. */
async function finds(page: Page): Promise<{ runs: boolean; beside: string | null }> {
  await page.keyboard.press("Control+p");
  await field(page).fill(NAME);
  await expect(entry(page)).toBeVisible();
  return entry(page).evaluate((item) => ({
    runs: item.getAttribute("aria-disabled") === "false",
    beside: item.children[1].textContent,
  }));
}

/** The number of the latest request for a copy that the page of `stands` made, of which there are `count` by now. */
async function pulled(page: Page, count: number): Promise<number> {
  const pulls = await asked(page, "clipboard_pull");
  expect(pulls).toHaveLength(count);
  expect(pulls[count - 1]).toMatchObject({ session: "1" });
  return pulls[count - 1].id as number;
}

/** Tells the page the copy that its request `id` asked for, as `texts`, one a part, and that it is whole. */
async function arrives(page: Page, id: number, texts: string[]): Promise<void> {
  const parts = texts.map((text, number) => ({ type: "part", id, number, text, last: number === texts.length - 1 }));
  await tell(page, parts);
  // Nothing of it is the browser's before the web monitor said that all of it came.
  expect((await writes(page)).at(-1)?.text).toBeUndefined();
  await tell(page, [{ type: "result", id, error: null }]);
}

/** An operating-system command that has a terminal copy `text`. */
const copying = (text: string) => `\x1b]52;c;${Buffer.from(text).toString("base64")}\x07`;

test("WCLIP-01: each copy toasts in both web views with its size alone, nothing of one crosses before the command, a tap on the toast copies nothing, and the web view that ran the command has the latest copy exactly @all", async ({
  page,
  context,
  web,
  clocks,
  used,
}) => {
  // Each begins with words that are looked for wherever a copy may not be.
  const first = "CLIP-FIRST-7Q2M of two";
  const second = "CLIP-SECOND-K4Z\r\n\tthe \x1b[31mlatest\x1b[0m \u{1F600}";
  const marks = [first.slice(0, 15), second.slice(0, 15)];
  marks.forEach((mark) => used.sessionText(mark));
  const wires = [new Wire(page)];
  await keepsWrites(page);
  const program = await shown(page, web, clocks, used);
  const other = await context.newPage();
  listens(other);
  wires.push(new Wire(other));
  await keepsWrites(other);
  await other.goto(web.address);
  await signedIn(other);
  const views = [page, other];

  for (const copy of [first, second]) {
    await program.writes(copying(copy));
    for (const view of views) {
      await expect(view.locator("#toast")).toContainText("Fixture");
      await expect(view.locator("#toast")).toContainText(`copied ${Buffer.byteLength(copy)} B`);
      expect(await written(view, marks)).toEqual([]);
    }
    if (copy === first) {
      await toastGoes(clocks, views);
    }
  }
  // A tap on the toast goes to its session, and fetches and writes nothing.
  await other.locator("#toast-go").click();
  await expect(other.locator('#sessions [aria-current="true"]')).toContainText("Fixture");
  for (const [at, view] of views.entries()) {
    await expect(view.locator("#toast")).toBeHidden();
    expect(wires[at].crossed(marks)).toEqual([]);
    expect(Wire.of(wires[at].came, "part")).toEqual([]);
    expect(Wire.of(wires[at].sent, "clipboard_pull")).toEqual([]);
    expect(await writes(view)).toEqual([]);
  }

  // The command, by its key, in the web view that the session was taken from: it shows the take control screen.
  await expect(page.locator("#take-control")).toBeVisible();
  await page.keyboard.press("Control+y");
  await expect(said(page)).toHaveText(WRITTEN);
  expect(await writes(page)).toEqual([{ during: "keydown", active: true, items: 1, types: ["text/plain"], text: second }]);
  expect(Wire.of(wires[0].sent, "clipboard_pull")).toMatchObject([{ session: program.session }]);
  expect(
    Wire.of(wires[0].came, "part")
      .map(({ text }) => text)
      .join(""),
  ).toBe(second);
  // The copy before it crossed to nobody, and this one to no other web view.
  expect(wires[0].crossed(marks)).toEqual([marks[1]]);
  expect(wires[1].crossed(marks)).toEqual([]);
  expect(Wire.of(wires[1].came, "part")).toEqual([]);
  expect(await writes(other)).toEqual([]);
  for (const view of views) {
    expect(await written(view, marks)).toEqual([]);
  }
});

test("WCLIP-06: each ending gives its own notice and writes nothing, and after one second the page says that it is fetching", async ({ page, web, clocks }) => {
  await keepsWrites(page);
  await stands(page, web);
  const endings = [
    ["no_copy", "This session has no copy"],
    ["ended", "The copy went with the session"],
    ["unreachable", "Cannot reach the session"],
    ["not_arrived", "The copy did not arrive"],
  ];
  for (const [at, [code, text]] of endings.entries()) {
    await test.step(code, async () => {
      await page.keyboard.press("Control+y");
      const id = await pulled(page, at + 1);
      if (code === "not_arrived") {
        // Lost part way: some of it came.
        await tell(page, [{ type: "part", id, number: 0, text: "half of a copy", last: false }]);
      }
      await tell(page, [{ type: "result", id, error: { code, text } }]);
      await expect(said(page)).toHaveText(text);
      await expect.poll(async () => (await writes(page))[at].text).toBeNull();
      // The line goes after its three seconds, and nothing else is said.
      await clocks.advance(3000);
      await expect(said(page)).toHaveText("");
    });
  }
  expect(await writes(page)).toHaveLength(endings.length);

  await page.keyboard.press("Control+y");
  const id = await pulled(page, endings.length + 1);
  await clocks.advance(999);
  await expect(said(page)).toHaveText("");
  await clocks.advance(1);
  await expect(said(page)).toHaveText("Fetching the copy…");
  await arrives(page, id, ["slow ", "copy"]);
  await expect(said(page)).toHaveText(WRITTEN);
  expect((await writes(page)).at(-1)?.text).toBe("slow copy");
});

test("WCLIP-07: the write begins inside the key press and inside the tap, and ends with the whole copy however late that comes @all", async ({ page, web, clocks }) => {
  await keepsWrites(page);
  await stands(page, web);
  const parts = ["one\r\n", "\ttwo \x1b[1m\u{1F600}", " three"];
  const began = { active: true, items: 1, types: ["text/plain"] };

  await page.keyboard.press("Control+y");
  // It began before anything was fetched, in the turn of the key.
  expect(await writes(page)).toEqual([{ during: "keydown", ...began }]);
  const first = await pulled(page, 1);
  await clocks.advance(LATE);
  expect((await writes(page))[0].text).toBeUndefined();
  await arrives(page, first, parts);
  await expect(said(page)).toHaveText(WRITTEN);
  expect(await writes(page)).toEqual([{ during: "keydown", ...began, text: parts.join("") }]);
  // Each part but the last was acknowledged.
  expect(await asked(page, "part_ack")).toEqual([0, 1].map((number) => ({ type: "part_ack", id: first, number })));

  expect(await finds(page)).toEqual({ runs: true, beside: "Ctrl+Y" });
  await entry(page).click();
  await expect(field(page)).toBeHidden();
  expect((await writes(page))[1]).toEqual({ during: "click", ...began });
  const second = await pulled(page, 2);
  await clocks.advance(LATE);
  await arrives(page, second, ["tapped"]);
  await expect(said(page)).toHaveText(WRITTEN);
  expect((await writes(page))[1]).toEqual({ during: "click", ...began, text: "tapped" });
  expect(await writes(page)).toHaveLength(2);
});

test("WCLIP-07: a write that the browser refuses is said without the text, which the page drops, and the command fetches again @all", async ({ page, web, browserName }) => {
  await keepsWrites(page, "refuses");
  await stands(page, web);
  await page.keyboard.press("Control+y");
  await expect(said(page)).toHaveText(REFUSED);
  const id = await pulled(page, 1);
  // The copy still comes, and the page keeps nothing of it. The words that are looked for are made in the page, so that the test holds them nowhere there.
  await page.evaluate((id) => {
    const mark = ["CLIP", "REFUSED", "9XW3"].join("-");
    says({ type: "part", id, number: 0, text: `${mark} one`, last: false });
    says({ type: "part", id, number: 1, text: `${mark} two`, last: true });
    says({ type: "result", id, error: null });
  }, id);
  await expect.poll(() => asked(page, "part_ack")).toEqual([{ type: "part_ack", id, number: 0 }]);
  await expect(said(page)).toHaveText(REFUSED);
  expect(await writes(page)).toEqual([{ during: "keydown", active: true, items: 1, types: ["text/plain"] }]);
  const held = ["CLIP-REFUSED-9XW3"];
  expect(await written(page, held)).toEqual([]);
  expect(browserName === "chromium" ? await remembered(page, held) : []).toEqual([]);

  await page.keyboard.press("Control+y");
  await pulled(page, 2);
  expect(await writes(page)).toHaveLength(2);
});

test("WCLIP-07: in a browser with no clipboard function the command is unavailable, with its reason, and nothing is fetched @all", async ({ page, web }) => {
  await keepsWrites(page, "none");
  await stands(page, web);
  expect(await page.evaluate(() => navigator.clipboard)).toBeUndefined();
  await page.keyboard.press("Control+y");
  expect(await finds(page)).toEqual({ runs: false, beside: "This browser has no clipboard function" });
  // Neither Enter nor a click does anything, and the palette stays. Playwright clicks nothing that is disabled unless it is forced to.
  await page.keyboard.press("Enter");
  await entry(page).click({ force: true });
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(terminal(page)).toBeFocused();
  await expect(said(page)).toHaveText("");
  expect(await asked(page, "clipboard_pull")).toEqual([]);
});

test("WCLIP-08: a lost connection ends a fetch, which writes nothing and is not resumed, and the command is unavailable while it is lost", async ({ page, web, clocks }) => {
  await keepsWrites(page);
  await stands(page, web);
  await page.keyboard.press("Control+y");
  const id = await pulled(page, 1);
  await tell(page, [{ type: "part", id, number: 0, text: "half of a copy", last: false }]);
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
  await expect(said(page)).toHaveText("The copy did not arrive");
  await expect.poll(async () => (await writes(page))[0].text).toBeNull();

  // By its key and from the palette nothing is fetched and no write begins.
  await page.keyboard.press("Control+y");
  expect(await finds(page)).toEqual({ runs: false, beside: "Not connected" });
  await page.keyboard.press("Enter");
  await entry(page).click({ force: true });
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Escape");
  // Nor later, by itself.
  await clocks.advance(60_000);
  await pulled(page, 1);
  expect(await writes(page)).toHaveLength(1);
  expect(await written(page, ["half of a copy"])).toEqual([]);
});
