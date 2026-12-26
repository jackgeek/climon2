// The paired browsers in Settings (#1360): WREV-05 and WREV-06 at the Page
// layer. The list is live, marks this browser and says nothing of which
// session another shows; a browser is renamed and revoked from it with no
// confirmation; and a web view offers no history and nothing that cuts a
// browser off but revoking it. Each expectation is written from those rows,
// from resolution #1132, items 4 and 15 to 20, and resolution #1139, item 8.
//
// The web monitor is real, and so is each browser: a browser context of its
// own, with its own key. That `c2 web list` says the same is held at the Web
// layer (`tests/web_list.rs`).
import type { Page } from "@playwright/test";
import { cut, watched } from "../attempts";
import { choose, shows } from "../drawn";
import { expect, test } from "../harness";
import { cards, facts, passes, settings, when } from "../paired";
import { SUGGESTED, another, enterCode, pair, signedIn } from "../pairing";
import { Program } from "../program";

/** A browser ID: the first 8 hexadecimal digits of a hash of its key. */
const ID = /^[0-9a-f]{8}$/;

/** One browser of a `browsers` message, as far as the scenario reads it. */
type Told = { id: string; views: number; since: number | null };

/**
 * Keeps the browsers of the last `browsers` message that the web monitor
 * sent to `page`, which says since when each has been connected.
 */
function told(page: Page): { browsers: Told[] } {
  const kept: { browsers: Told[] } = { browsers: [] };
  page.on("websocket", (socket) => {
    socket.on("framereceived", ({ payload }) => {
      const message = JSON.parse(payload.toString()) as { type: string; browsers: Told[] };
      if (message.type === "browsers") {
        kept.browsers = message.browsers;
      }
    });
  });
  return kept;
}

/** What the page says of what just happened. */
const said = (page: Page) => page.locator("#said");

/** The words on each card, in the list's order: its name and its tags. */
function heads(page: Page): Promise<string[][]> {
  return page.locator("#browsers > li > .card").evaluateAll((heads) =>
    heads.map((head) =>
      [...head.children].filter((part) => !(part as HTMLElement).hidden).map((part) => part.textContent ?? ""),
    ),
  );
}

test("WREV-05 the list in a web view is live, marks this browser, and says nothing of another's session", async ({
  page,
  browser,
  web,
  clocks,
  used,
  browserName,
}) => {
  const name = SUGGESTED[browserName];
  const list = told(page);
  const program = await Program.start(web, "Fixture", used);
  await program.writes("ready");
  await pair(page, web, clocks, used);
  await passes(clocks, 60_000);
  const other = await another(browser, clocks);
  await pair(other, web, clocks, used);
  // The other browser shows a session.
  await choose(other, "Fixture");
  await shows(other, clocks, "ready");
  const [mine, theirs] = await web.paired();

  // Two browsers that share a name, each with a card: this one is marked.
  await settings(page, "Paired browsers");
  await expect(page.locator("#browsers-summary")).toHaveText("2 paired browsers, 2 connected");
  expect(await heads(page)).toEqual([
    [name, "This browser", "Connected"],
    [name, "Connected"],
  ]);
  await expect(cards(page, name)).toHaveCount(2);
  // In the order of pairing: this browser's, then the other's, whatever each is named later.
  const [own, others] = [page.locator("#browsers > li").first(), page.locator("#browsers > li").nth(1)];
  for (const card of [own, others]) {
    await expect(card.locator(".card")).toHaveAttribute("aria-expanded", "false");
    await card.locator(".card").click();
    await expect(card.locator(".card")).toHaveAttribute("aria-expanded", "true");
  }
  const address = web.address.slice(0, -1);
  const first = await facts(own);
  expect(first).toEqual({
    "Browser ID": expect.stringMatching(ID),
    Connection: `1 web view, since ${when(list.browsers[0].since as number)}`,
    Paired: when(mine.paired as number),
    "Last used": "Now",
    Notifications: "Off",
    Address: address,
  });
  // Since the moments after it was paired.
  const connected = list.browsers[1].since as number;
  expect(connected - (theirs.paired as number)).toBeLessThan(60);
  expect(connected).toBeGreaterThanOrEqual(theirs.paired as number);
  const second = await facts(others);
  expect(second).toEqual({
    "Browser ID": expect.stringMatching(ID),
    Connection: `1 web view, since ${when(list.browsers[1].since as number)}`,
    Paired: when(theirs.paired as number),
    "Last used": "Now",
    Notifications: "Off",
    Address: address,
  });
  // The pairings were made a minute apart, and the list says so.
  expect(second.Paired).not.toBe(first.Paired);
  // Their browser IDs tell them apart, and this browser's is the one its own tab says.
  expect(second["Browser ID"]).not.toBe(first["Browser ID"]);
  await page.getByRole("tab", { name: "This browser", exact: true }).click();
  await expect(page.locator("#browser-id")).toHaveText(first["Browser ID"]);
  await expect(page.locator("#browser-name")).toHaveText(name);
  await page.getByRole("tab", { name: "Paired browsers", exact: true }).click();
  // The cards are open still.
  await expect(others.locator(".card")).toHaveAttribute("aria-expanded", "true");

  // Nothing in Settings says which session the other browser shows.
  await expect(other.locator("#header")).toContainText("Fixture");
  for (const pane of ["#pane-paired-browsers", "#pane-this-browser"]) {
    const holds = (await page.locator(pane).innerHTML()).toLowerCase();
    for (const word of ["fixture", "session", program.session.toLowerCase()]) {
      expect(holds).not.toContain(word);
    }
  }

  // The other browser opens a second web view, and the list follows.
  const tab = await other.context().newPage();
  await tab.goto(web.address);
  await signedIn(tab);
  await expect(others.locator("dd").nth(1)).toHaveText(`2 web views, since ${when(connected)}`);
  // It renames itself, in its own Settings, by the keyboard alone.
  await settings(tab, "This browser");
  const pane = tab.getByRole("tabpanel", { name: "This browser" });
  await pane.getByRole("button", { name: "Rename" }).focus();
  await tab.keyboard.press("Enter");
  await expect(pane.getByRole("textbox", { name: "New name" })).toBeFocused();
  await expect(pane.getByRole("textbox", { name: "New name" })).toHaveValue(name);
  await tab.keyboard.type("  Kitchen tablet ");
  await tab.keyboard.press("Enter");
  await expect(said(tab)).toHaveText("The browser is now named Kitchen tablet.");
  await expect(tab.locator("#browser-name")).toHaveText("Kitchen tablet");
  await expect(pane.getByRole("button", { name: "Rename" })).toBeFocused();
  expect(await heads(page)).toEqual([
    [name, "This browser", "Connected"],
    ["Kitchen tablet", "Connected"],
  ]);
  // The card that was open is open still, and is the same browser.
  await expect(others.locator(".card")).toHaveAttribute("aria-expanded", "true");
  expect((await facts(cards(page, "Kitchen tablet")))["Browser ID"]).toBe(second["Browser ID"]);
  expect((await web.paired()).map((one) => one.name)).toEqual([name, "Kitchen tablet"]);

  // It leaves, a web view at a time. Its last use is then the moment it left.
  await passes(clocks, 120_000);
  await tab.close();
  await expect(others.locator("dd").nth(1)).toHaveText(/^1 web view, since /);
  await other.goto("about:blank");
  await expect(page.locator("#browsers-summary")).toHaveText("2 paired browsers, 1 connected");
  expect(await heads(page)).toEqual([
    [name, "This browser", "Connected"],
    ["Kitchen tablet", "Not connected"],
  ]);
  const left = (await web.paired())[1].used as number;
  expect(left).toBeGreaterThan(theirs.paired as number);
  expect(await facts(others)).toMatchObject({ Connection: "Not connected", "Last used": when(left) });

  // A name is text, whatever it holds, and is cut as the web monitor keeps it.
  const card = cards(page, "Kitchen tablet");
  await card.getByRole("button", { name: "Rename" }).click();
  await card.getByRole("textbox", { name: "New name" }).fill("<img src=x onerror=alert(1)> &amp; <b>bold</b>");
  await card.getByRole("button", { name: "Save" }).click();
  const markup = "<img src=x onerror=alert(1)> &amp; <b>bold</b>";
  await expect(cards(page, markup)).toHaveCount(1);
  await expect(page.locator("#browsers img, #browsers b")).toHaveCount(0);
  expect((await web.paired())[1].name).toBe(markup);
  // A name of nothing that can be shown is not sent.
  await cards(page, markup).getByRole("button", { name: "Rename" }).click();
  const field = cards(page, markup).getByRole("textbox", { name: "New name" });
  await field.fill("   ");
  await expect(cards(page, markup).getByRole("button", { name: "Save" })).toBeDisabled();
  // Escape abandons the new name, and Settings stay open.
  await field.press("Escape");
  await expect(field).toBeHidden();
  await expect(page.locator("#settings-panel")).toBeVisible();
  await expect(cards(page, markup).getByRole("button", { name: "Rename" })).toBeFocused();
  await other.context().close();
});

test("WREV-06 a browser that connects changes the list and shows no toast, and only revoking cuts one off", async ({
  page,
  browser,
  web,
  clocks,
  used,
  browserName,
}) => {
  const name = SUGGESTED[browserName];
  await pair(page, web, clocks, used);
  const other = await another(browser, clocks);
  await pair(other, web, clocks, used);
  await other.goto("about:blank");
  await settings(page, "Paired browsers");
  await expect(page.locator("#browsers-summary")).toHaveText("2 paired browsers, 1 connected");
  const records = async () =>
    (await web.log()).split("\n").filter((line) => line.includes("web view connected")).length;
  const before = { records: await records(), printed: web.printed() };

  // The second paired browser connects.
  await other.goto(web.address);
  await signedIn(other);
  await expect(page.locator("#browsers-summary")).toHaveText("2 paired browsers, 2 connected");
  // The list changed, the log has a record and the terminal a line. No toast shows.
  expect(await records()).toBe(before.records + 1);
  expect(web.printed().slice(before.printed.length)).toContain("connected");
  await expect(said(page)).toHaveText("");

  // A stranger's wrong code, which is refused, shows nowhere in the web view.
  const listed = await page.locator("#settings-panel").innerText();
  const stranger = await another(browser, clocks);
  await stranger.goto(web.address);
  used.pairingCode("2345 6789");
  await enterCode(stranger, "2345 6789");
  await expect(stranger.locator("#pairing-said")).toHaveText(/^That code was not accepted\./);
  await passes(clocks, 8_000);
  expect(await page.locator("#settings-panel").innerText()).toBe(listed);
  await expect(said(page)).toHaveText("");

  // The web view offers no history, and nothing for another browser but Rename and Revoke.
  for (const tab of ["This browser", "Notifications", "Key row", "Passkeys", "Paired browsers"]) {
    await page.getByRole("tab", { name: tab, exact: true }).click();
    const text = await page.getByRole("tabpanel", { name: tab, exact: true }).innerText();
    expect(text).not.toMatch(/history|disconnect|refused|earlier|past/i);
  }
  const [own, theirs] = [cards(page, name).first(), cards(page, name).last()];
  await own.locator(".card").click();
  await theirs.locator(".card").click();
  await expect(theirs.getByRole("button")).toHaveText([/./, "Rename", "Revoke"]);
  await expect(own.getByRole("button")).toHaveText([/./, "Rename", "Add a passkey", "Forget this browser"]);

  // Revoke asks nothing first: the other browser is cut off at once, and the list has one card.
  await theirs.getByRole("button", { name: "Revoke" }).focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("#browsers > li")).toHaveCount(1);
  await expect(page.locator("#browsers-summary")).toHaveText("1 paired browser, 1 connected");
  await expect(page.getByRole("dialog")).toHaveCount(1);
  // The keyboard is in Settings still.
  await expect(page.getByRole("tab", { name: "Paired browsers", exact: true })).toBeFocused();
  await expect(other.locator("#pairing-said")).toHaveText(
    "This browser is no longer paired with this web monitor. It was revoked, or went unused too long.",
  );
  expect((await web.paired()).length).toBe(1);
  await other.context().close();
  await stranger.context().close();
});

test("WREV-05 while the connection is lost the list is the last that was told, and asks for nothing", async ({
  page,
  context,
  browser,
  web,
  clocks,
  used,
  browserName,
}) => {
  const name = SUGGESTED[browserName];
  await watched(page);
  await pair(page, web, clocks, used);
  const other = await another(browser, clocks);
  await pair(other, web, clocks, used);
  await settings(page, "Paired browsers");
  const theirs = page.locator("#browsers > li").nth(1);
  await theirs.locator(".card").click();
  await theirs.getByRole("button", { name: "Rename" }).click();

  // This browser loses its network, and its web view its connection.
  await context.setOffline(true);
  await cut(page);
  await expect(page.locator("#lost")).toBeVisible();
  const pairs = page.getByRole("button", { name: "Pair a browser", exact: true });
  await expect(pairs).toBeDisabled();
  await expect(theirs.getByRole("button", { name: "Revoke" })).toBeDisabled();
  await expect(theirs.getByRole("button", { name: "Save" })).toBeDisabled();
  // Enter in the name asks for nothing either.
  await theirs.getByRole("textbox", { name: "New name" }).fill("Other");
  await theirs.getByRole("textbox", { name: "New name" }).press("Enter");
  await expect(page.locator("#browsers")).toHaveCSS("filter", "grayscale(1)");
  // The other browser leaves meanwhile. The list here is the last that was told.
  await other.goto("about:blank");
  await passes(clocks, 8_000);
  await expect(page.locator("#lost")).toBeVisible();
  await expect(page.locator("#browsers-summary")).toHaveText("2 paired browsers, 2 connected");
  expect((await web.paired()).map((one) => one.name)).toEqual([name, name]);

  // Connected again, the list is the web monitor's, and everything can be asked for.
  await context.setOffline(false);
  await expect(page.locator("#lost")).toBeHidden();
  await expect(page.locator("#browsers-summary")).toHaveText("2 paired browsers, 1 connected");
  await expect(page.locator("#browsers")).toHaveCSS("filter", "none");
  await expect(pairs).toBeEnabled();
  await expect(theirs.getByRole("button", { name: "Revoke" })).toBeEnabled();
  // The name that was being typed is still there, and is saved now.
  await theirs.getByRole("button", { name: "Save" }).click();
  await expect(cards(page, "Other")).toHaveCount(1);
  expect((await web.paired()).map((one) => one.name)).toEqual([name, "Other"]);
  await other.context().close();
});
