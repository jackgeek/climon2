// The page's list of sessions (#1337) in a real browser. The test feeds
// the page what the web monitor would tell it.
import { PREFERENCES, feed, row, sessions } from "../fed";
import { expect, test } from "../harness";

test("a session's text is listed as text and never as markup @all", async ({
  page,
  web,
  used,
}) => {
  used.sessionText("<b id=markup>bold</b>");
  await page.goto(web.address);
  await expect(page.locator("#sessions")).toBeHidden();
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();

  await feed(page, [
    PREFERENCES,
    sessions([
      row("2", { order: 3 }),
      row("1", { title: "<b id=markup>bold</b>", status: "Running", order: 2 }),
    ]),
  ]);

  await expect(page.locator("#sessions li")).toHaveText([
    "<b id=markup>bold</b> Running",
    "bash Idle",
  ]);
  await expect(page.locator("#markup")).toHaveCount(0);
  await expect(page.locator("#terminal .xterm-screen")).toBeVisible();
});
