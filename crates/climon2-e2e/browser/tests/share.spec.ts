// WSEL-01 and WSEL-09 at the Page layer (#1368): two pages of one browser
// show one session of a real web monitor. The page that loses the session
// shows the take control screen, with nothing of the session anywhere in
// it, and its Take control button acts once. Every expectation is written
// from the acceptance rows, from the owner's words for the screen and from
// the web view protocol's pages, and what the page shows is read from the
// browser.
import type { Page } from "@playwright/test";
import { choose, drawing, drawn, shows, texts } from "../drawn";
import { Frames } from "../frames";
import { type Clocks, expect, test } from "../harness";
import { signedIn } from "../pairing";
import { shown } from "../shown";

const ELSEWHERE = "This session is being viewed elsewhere.";

/** Lets frames pass until `page` shows the take control screen, or shows it no more. */
async function takeControlScreen(page: Page, clocks: Clocks, there: boolean): Promise<void> {
  await drawing(clocks, `the take control screen ${there ? "to come" : "to go"}`, async () =>
    (await page.locator("#take-control").isVisible()) === there ? true : undefined,
  );
}

/** Everything of `page` that a session's text could be read from: its document, the rows it draws and its fields. */
async function everything(page: Page): Promise<string> {
  const rows = texts(await drawn(page)).join("\n");
  const values = await page.evaluate(() =>
    [...document.querySelectorAll("textarea, input")]
      .map((field) => (field as HTMLInputElement).value)
      .join("\n"),
  );
  return [await page.content(), rows, values, await page.title()].join("\n");
}

test("WSEL-01: a page that loses its session to another shows the take control screen and nothing of the session @all", async ({ page, context, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  for (const text of ["SECRET-SHOWN", "SECRET-LATER"]) {
    used.sessionText(text);
  }
  await program.writes("\r\nSECRET-SHOWN");
  await shows(page, clocks, "SECRET-SHOWN");
  expect(await everything(page)).toContain("SECRET-SHOWN");
  await page.keyboard.type("a");
  await program.gets("a");

  // Another page of the same browser chooses the session: one click.
  const other = await context.newPage();
  await other.goto(web.address);
  await signedIn(other);
  await choose(other, "Fixture");
  await shows(other, clocks, "SECRET-SHOWN");
  await takeControlScreen(page, clocks, true);
  await takeControlScreen(other, clocks, false);

  await expect(page.locator("#take-control-says")).toHaveText(ELSEWHERE);
  const button = page.getByRole("button", { name: "Take control" });
  await expect(button).toBeVisible();
  await expect(button).toBeEnabled();
  await expect(page.locator("#control")).toHaveText("Not controlling");
  await expect(page.locator("#error")).toHaveText("");
  // The screen lies over all of the terminal.
  const [screen, terminal] = await Promise.all(
    ["#take-control", "#terminal"].map((part) => page.locator(part).boundingBox()),
  );
  expect(screen).toEqual(terminal);
  // What the page says at the foot of the session hides none of its words.
  const edges = await page.evaluate(() => {
    const said = document.getElementById("said") as HTMLElement;
    said.textContent = "Some input was not sent: the session could not take it";
    const edges = ["take-control-says", "take-control-button", "said"].map((part) => {
      const { top, bottom } = (document.getElementById(part) as HTMLElement).getBoundingClientRect();
      return [top, bottom];
    });
    said.textContent = "";
    return edges.flat();
  });
  expect(edges).toEqual([...edges].sort((one, other) => one - other));
  expect(edges[5]).toBeGreaterThan(edges[4]);
  expect(await everything(page)).not.toContain("SECRET");

  // What the session writes now comes to the other page alone, and what is
  // typed at the take control screen reaches no session.
  const came = frames.latest.bytes.length;
  await program.writes("\r\nSECRET-LATER");
  await shows(other, clocks, "SECRET-LATER");
  await page.bringToFront();
  await page.keyboard.type("LOST");
  await other.bringToFront();
  await other.keyboard.type("b");
  await program.gets("ab");
  expect(frames.latest.bytes.length).toBe(came);
  expect(frames.typed.map(([, input]) => input).join("")).toBe("a");
  expect(await everything(page)).not.toContain("SECRET");
});

test("WSEL-09: Take control takes the session back once, however often it is pressed, by the mouse or the keyboard @all", async ({ page, context, web, clocks, used }) => {
  const sent: string[] = [];
  page.on("websocket", (socket) =>
    socket.on("framesent", ({ payload }) => {
      if (typeof payload === "string" && payload.includes("session_take_control")) {
        sent.push(payload);
      }
    }),
  );
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  const other = await context.newPage();
  const theirs = new Frames(other);
  await other.goto(web.address);
  await signedIn(other);
  await choose(other, "Fixture");
  await shows(other, clocks, "ready");
  await takeControlScreen(page, clocks, true);

  // Pressed three times at once: the page asks once, and the button says so.
  await page.bringToFront();
  const pictures = frames.shows.length;
  // The button is read in the same turn of the page: the session may be the
  // page's again, and the screen gone, before the test looks next.
  const disabled = await page.evaluate(() => {
    const button = document.getElementById("take-control-button") as HTMLButtonElement;
    for (let pressed = 0; pressed < 3; pressed += 1) {
      button.click();
    }
    return button.disabled;
  });
  expect(disabled).toBe(true);
  await shows(page, clocks, "ready");
  await takeControlScreen(page, clocks, false);
  await takeControlScreen(other, clocks, true);
  expect(sent.map((message) => JSON.parse(message).session)).toEqual([program.session]);
  expect(frames.shows.length).toBe(pictures + 1);
  await expect(other.locator("#take-control-says")).toHaveText(ELSEWHERE);
  // The keyboard is the session's again.
  await page.keyboard.type("a");
  await program.gets("a");

  // The other page takes it with the keyboard, and what it types then is
  // the session's. The first page typed meanwhile at nothing.
  const before = theirs.shows.length;
  await other.bringToFront();
  await other.getByRole("button", { name: "Take control" }).focus();
  await other.keyboard.press("Enter");
  await shows(other, clocks, "ready");
  await takeControlScreen(other, clocks, false);
  await takeControlScreen(page, clocks, true);
  expect(theirs.shows.length).toBe(before + 1);
  await other.keyboard.type("b");
  await program.gets("ab");
  await page.bringToFront();
  await page.keyboard.type("LOST");
  await other.bringToFront();
  await other.keyboard.type("c");
  await program.gets("abc");
  // Neither took it back by itself.
  expect([frames.shows.length, theirs.shows.length]).toEqual([pictures + 1, before + 1]);
  expect(sent.length).toBe(1);
});
