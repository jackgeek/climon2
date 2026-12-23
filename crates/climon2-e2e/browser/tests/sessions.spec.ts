// The page's list of sessions (#1337) in a real browser. The page does not
// sign in yet (#1336), so the test hands the page's own script a socket of
// its own and sends on it what the web monitor would.
import { expect, test } from "../harness";

test("a session's text is listed as text and never as markup @all", async ({
  page,
  web,
  used,
}) => {
  used.sessionText("<b id=markup>bold</b>");
  await page.goto(web.address);
  const script = await page.locator("script[type=module]").getAttribute("src");
  await expect(page.locator("#sessions")).toBeHidden();

  await page.evaluate(async (script) => {
    const { signedIn } = await import(script);
    const socket = { onmessage: null as ((event: object) => void) | null, send() {}, close() {} };
    signedIn(socket, () => {});
    const row = { name: null, title: null, command: "bash", changed: 1 };
    const rows = [
      { ...row, session: "2", status: "Idle", order: 3 },
      { ...row, session: "1", title: "<b id=markup>bold</b>", status: "Running", order: 2 },
    ];
    const message = { type: "sessions", rows, gone: [], complete: true };
    socket.onmessage?.({ data: JSON.stringify(message) });
  }, script as string);

  await expect(page.locator("#sessions li")).toHaveText([
    "<b id=markup>bold</b> Running",
    "bash Idle",
  ]);
  await expect(page.locator("#markup")).toHaveCount(0);
  await expect(page.locator("#terminal .xterm-screen")).toBeVisible();
});
