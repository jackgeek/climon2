// WSEL-03 at the Page layer (#1370): where a page goes that its user opens
// or reloads. The web monitor, its sessions and the browsers' pairings are
// real. Every expectation is written from the acceptance row, from
// resolution #239, item 5, and from the web view protocol's Hello section,
// and what the page shows is read from the browser. That a session is taken
// from no other client is held at the Web layer (`tests/web_reopen.rs`).
import { readdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { stored } from "../blanket";
import { choose, drawing, shows } from "../drawn";
import { expect, test } from "../harness";
import { pair, signedIn } from "../pairing";
import { PHONE } from "../phone";
import { Program } from "../program";
import { shown } from "../shown";

/** Holds that `page` has no session and says nothing of one, or of an error. */
async function hasNoSession(page: Page): Promise<void> {
  await expect(page.locator('#sessions [aria-current="true"]')).toHaveCount(0);
  await expect(page.locator("#take-control")).toBeHidden();
  await expect(page.locator("#error")).toHaveText("");
  await expect(page.locator("#said")).toHaveText("");
}

test("WSEL-03: a page that is reloaded or opened in a second tab goes to the session shown last @all", async ({ page, context, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  await page.reload();
  await signedIn(page);
  await shows(page, clocks, "ready");
  await page.keyboard.type("a");
  await program.gets("a");

  const second = await context.newPage();
  await second.goto(web.address);
  await signedIn(second);
  await shows(second, clocks, "ready");
  await drawing(clocks, "the first tab to lose the session", async () =>
    (await page.locator("#take-control").isVisible()) ? true : undefined,
  );
  await expect(page.locator("#take-control-says")).toHaveText("This session is being viewed elsewhere.");
  await second.keyboard.type("b");
  await program.gets("ab");

  // The browser holds nothing of it: not the session, nor its address.
  const kept = (await stored(context, web)).join("\n");
  expect(kept).not.toContain(program.session);
  for (const one of [page, second]) {
    expect(one.url()).toBe(web.address);
    expect(await one.evaluate(() => [history.length > 0, history.state, name])).toEqual([true, null, ""]);
  }
});

test("WSEL-03: another paired browser goes to its own last session, which is none at first @all", async ({ browser, page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const context = await browser.newContext();
  const other = await context.newPage();
  await clocks.joins(other);
  await pair(other, web, clocks, used);
  await expect(other.locator("#sessions li")).toHaveCount(1);
  await hasNoSession(other);
  await other.reload();
  await signedIn(other);
  await hasNoSession(other);
  await expect(page.locator("#take-control")).toBeHidden();

  await choose(other, "Fixture");
  await shows(other, clocks, "ready");
  await other.reload();
  await signedIn(other);
  await shows(other, clocks, "ready");
  await other.keyboard.type("a");
  await program.gets("a");
  await context.close();
});

test("WSEL-03: with its last session ended a page opens on the sessions list, with no error @all", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  used.sessionText("Passing");
  const over = join(web.folder, "over");
  const passing = await web.session(
    `printf '\\033]2;Passing\\007here'; until [ -e "$HOME/over" ]; do sleep 0.05; done`,
    () => writeFile(over, ""),
  );
  await choose(page, "Passing");
  await shows(page, clocks, "here");
  await writeFile(over, "");
  // Its record goes with it.
  const records = () => readdir(join(web.home, "sessions"));
  await expect.poll(async () => (await records()).join()).not.toContain(passing);
  await page.reload();
  await signedIn(page);
  await hasNoSession(page);
  await expect(page.locator("#sessions li").filter({ hasText: "Fixture" })).toBeVisible();
  // It is listed still, with a history that the page did not open.
  await expect(page.locator("#sessions li").filter({ hasText: "Passing" })).toBeVisible();

  // It has no other session, and what it shows next is the user's choice.
  await choose(page, "Fixture");
  await shows(page, clocks, "ready");
  await page.keyboard.type("a");
  await program.gets("a");
});

test("WSEL-03: in the phone layout the sessions list is open until there is a session @all", async ({ page, context, web, clocks, used }) => {
  await page.setViewportSize(PHONE);
  await pair(page, web, clocks, used);
  await expect(page.locator("#search")).toBeVisible();
  await hasNoSession(page);

  // The user closes it, and it does not come back by itself.
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  const program = await Program.start(web, "Fixture", used);
  await program.writes("ready");
  await page.getByRole("button", { name: "Sessions and commands" }).click();
  await page.locator("#list-rows li").filter({ hasText: "Fixture" }).click();
  await shows(page, clocks, "ready");
  await expect(page.locator("#list")).toBeHidden();

  // Another tab has the session at once, and nothing lies over it.
  const second = await context.newPage();
  await second.setViewportSize(PHONE);
  await second.goto(web.address);
  await signedIn(second);
  await shows(second, clocks, "ready");
  await expect(second.locator("#list")).toBeHidden();
  await second.keyboard.type("a");
  await program.gets("a");
});
