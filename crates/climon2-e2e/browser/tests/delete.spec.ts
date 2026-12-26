// WSEL-11 at the Page layer (#1373): how a user deletes a session in a web
// view. What the page asks of the web monitor is read from a page that the
// test feeds, and what becomes of a session, and of the web views that had it
// selected, from a real web monitor with real sessions. Every expectation is
// written from the acceptance row, from resolution #1137 and from the web
// view protocol's page for `session_delete`.
import type { Page } from "@playwright/test";
import { waits } from "../attempts";
import { choose, drawing, shows } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { type Clocks, expect, test } from "../harness";
import { pair, signedIn } from "../pairing";
import { CONFIRMATION, confirms } from "../panels";
import { PHONE, Touch, middle, takesText } from "../phone";
import { Program } from "../program";
import { resizeWindow } from "../room";
import { shown } from "../shown";

const WIDE = { width: 1280, height: 720 };
const LAYOUTS = [
  { name: "wide", ...WIDE },
  { name: "phone", ...PHONE },
] as const;

const REMOVE = { state: "succeeded", letter: "✓", status: "Succeeded", delete: "remove", delete_label: "Remove" };
const PENDING = { state: "terminating", letter: "T", status: "Terminating", delete: "pending", delete_label: null };

/** A web view that shows the session `alpha`, beside those of `rows`. */
function beside(...rows: object[]): object[] {
  const live = { view: "live", control: "controlling", message: null, older_omitted: false };
  const list = sessions([row("alpha", { title: "alpha", order: 0 }), ...rows]);
  return [PREFERENCES, list, { type: "selection", session: "alpha", ...live }];
}

const beta = (rest: object = {}) => row("beta", { title: "beta", order: 1, state: "running", letter: "R", status: "Running", ...rest });
const confirmation = (page: Page) => page.getByRole("dialog", { name: CONFIRMATION.name });
const sidebarRow = (page: Page, session: string) => page.locator(`#sessions button[data-session="${session}"]`);
const news = (...rows: object[]) => ({ type: "sessions", rows, gone: [], complete: true });
const gone = (...names: string[]) => ({ type: "sessions", rows: [], gone: names, complete: true });

/** The highlighted row of the sessions list. */
const highlighted = (page: Page) => page.locator('#list-rows [aria-selected="true"]');

/** Opens the confirmation of a Delete of `session` on its row of the sidebar. */
async function deletes(page: Page, session: string): Promise<void> {
  await sidebarRow(page, session).focus();
  await page.keyboard.press("Delete");
  await expect(confirmation(page)).toBeVisible();
}

test("WSEL-11: Delete names the session and what will happen, and Cancel comes first @all", async ({ page, web }) => {
  const finished = row("gamma", { name: "gamma", title: "build", machine: "laptop", order: 2, ...REMOVE });
  await fed(page, web, beside(beta(), finished));
  const dialog = confirmation(page);
  for (const [session, label, status, machine, does] of [
    ["beta", "beta", "Running", null, "Terminate and remove"],
    ["gamma", "gamma • build", "Succeeded", "laptop", "Remove"],
  ] as const) {
    await deletes(page, session);
    await expect(dialog.locator("#delete-label")).toHaveText(label);
    await expect(dialog.locator("#delete-status")).toHaveText(status);
    if (machine) {
      await expect(dialog.locator("#delete-machine")).toHaveText(machine);
    } else {
      await expect(dialog.locator("#delete-machine")).toBeHidden();
    }
    await expect(dialog.getByRole("button")).toHaveText(["", "Cancel", does]);
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    // Cancel has the keyboard: Enter abandons it, and the row has the keyboard again.
    await page.keyboard.press("Enter");
    await expect(dialog).toBeHidden();
    await expect(sidebarRow(page, session)).toBeFocused();
  }
  // One that is being deleted already offers nothing.
  await tell(page, [news(beta(PENDING))]);
  await expect(sidebarRow(page, "beta")).toContainText("Terminating");
  await sidebarRow(page, "beta").focus();
  await page.keyboard.press("Delete");
  await expect(dialog).toBeHidden();
  expect(await asked(page, "session_delete")).toEqual([]);
});

for (const layout of LAYOUTS) {
  test(`WSEL-11: a Delete that is confirmed is asked for once: ${layout.name} @all`, async ({ page, web }) => {
    await fed(page, web, beside(beta()));
    await confirms(page, "beta", layout);
    await page.screenshot({ path: test.info().outputPath("over-the-list.png") });
    await page.keyboard.press("ArrowRight");
    // The keyboard repeats the key for as long as it is held.
    for (let time = 0; time < 4; time += 1) {
      await page.keyboard.down("Enter");
    }
    await page.keyboard.up("Enter");
    await expect(confirmation(page)).toBeHidden();
    const search = page.getByRole("combobox", { name: "Search sessions" });
    await expect(search).toBeFocused();
    const once = { type: "session_delete", session: "beta", offer: "terminate" };
    expect(await asked(page, "session_delete")).toEqual([expect.objectContaining(once)]);
    // It goes from the list, and the row before the last one is highlighted in its place. Another Delete is for that one.
    await search.fill("");
    await page.keyboard.press("ArrowDown");
    await tell(page, [news(beta(PENDING))]);
    await tell(page, [gone("beta")]);
    await expect(page.locator("#list-rows li")).toHaveCount(1);
    await expect(highlighted(page)).toHaveAttribute("title", /^alpha\n/);
    await page.keyboard.press("Delete");
    await expect(confirmation(page).locator("#delete-label")).toHaveText("alpha");
    await page.keyboard.press("Escape");
    expect(await asked(page, "session_delete")).toHaveLength(1);
    // Nothing of it chose a session.
    expect(await asked(page, "session_select")).toEqual([]);
  });
}

/** Rows after `alpha`, in this order. */
const after = (...names: string[]) => names.map((title, at) => row(title, { title, order: at + 1 }));

for (const layout of LAYOUTS) {
  test(`#2211: after a Delete the sessions list highlights the neighbour, and after another user's none: ${layout.name} @all`, async ({ page, web }) => {
    await fed(page, web, beside(...after("beta", "gamma", "delta")));
    await confirms(page, "beta", layout);
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Enter");
    await page.locator("#search").fill("");
    await expect(highlighted(page)).toHaveAttribute("title", /^beta\n/);
    await tell(page, [news(beta(PENDING))]);
    await expect(highlighted(page)).toHaveAttribute("title", /^beta\n/);
    // The row that is at its place now.
    await tell(page, [gone("beta")]);
    await expect(highlighted(page)).toHaveAttribute("title", /^gamma\n/);
    await expect(page.getByRole("combobox", { name: "Search sessions" })).toHaveAttribute("aria-activedescendant", "row-gamma");
    // One that this user did not delete leaves none highlighted.
    await tell(page, [news(row("gamma", { title: "gamma", order: 2, ...PENDING }))]);
    await tell(page, [gone("gamma")]);
    await expect(page.locator("#list-rows li")).toHaveCount(2);
    await expect(highlighted(page)).toHaveCount(0);
    expect(await asked(page, "session_select")).toEqual([]);
  });
}

test("#2211: after a Delete in the sidebar the keyboard is on the neighbour, by which the next is deleted @all", async ({ page, web }) => {
  await fed(page, web, beside(...after("beta", "gamma", "delta")));
  for (const [session, neighbour] of [
    ["beta", "gamma"],
    // The last of the list has only one before it.
    ["delta", "gamma"],
  ]) {
    await deletes(page, session);
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Enter");
    await expect(sidebarRow(page, session)).toBeFocused();
    await tell(page, [gone(session)]);
    await expect(sidebarRow(page, neighbour)).toBeFocused();
  }
  // One that goes by itself leaves the keyboard in the sidebar, on no row.
  await tell(page, [gone("gamma")]);
  await expect(page.locator("#sessions")).toBeFocused();
  expect(await asked(page, "session_select")).toEqual([]);
});

test("WSEL-11: what is asked for is what the confirmation offered, whatever its session became @all", async ({ page, web }) => {
  await fed(page, web, beside(beta()));
  const dialog = confirmation(page);
  await deletes(page, "beta");
  await tell(page, [news(beta(REMOVE))]);
  // It says how the session stands, and offers what it offered.
  await expect(dialog.locator("#delete-status")).toHaveText("Succeeded");
  await expect(dialog.getByRole("button")).toHaveText(["", "Cancel", "Terminate and remove"]);
  await dialog.getByRole("button", { name: "Terminate and remove" }).click();
  const [request, ...more] = await asked(page, "session_delete");
  expect(more).toEqual([]);
  expect(request).toMatchObject({ session: "beta", offer: "terminate" });
  const error = { code: "conflict", text: null };
  await tell(page, [{ type: "result", id: request.id, error }]);
  await expect(page.locator("#said")).toHaveText("Not deleted: the session has changed");
  await expect(dialog).toBeHidden();
  // It is the user's to ask again, for what is offered now.
  await deletes(page, "beta");
  await dialog.getByRole("button", { name: "Remove", exact: true }).click();
  expect((await asked(page, "session_delete"))[1]).toMatchObject({ session: "beta", offer: "remove" });
});

test("WSEL-11: a confirmation is over once its session is gone or deleted from elsewhere @all", async ({ page, web }) => {
  await fed(page, web, beside(beta(), row("gamma", { title: "gamma", order: 2 })));
  await deletes(page, "beta");
  // Another session's news leaves it.
  await tell(page, [gone("gamma")]);
  await expect(confirmation(page)).toBeVisible();
  await tell(page, [news(beta(PENDING))]);
  await expect(confirmation(page)).toBeHidden();
  await expect(sidebarRow(page, "beta")).toBeFocused();
  await tell(page, [news(beta())]);
  await deletes(page, "beta");
  await tell(page, [gone("beta")]);
  await expect(confirmation(page)).toBeHidden();
  await expect(page.locator("#scrim")).toBeHidden();
  // Nothing of the session is left in the page.
  expect(await page.content()).not.toContain("beta");
  expect(await asked(page, "session_delete")).toEqual([]);
});

test("WSEL-11: a confirmation stays open, with its keyboard, when the layout changes @all", async ({ page, web }) => {
  await fed(page, web, beside(beta({ machine: "laptop" })));
  await expect(page.locator("#load-screen")).toBeHidden();
  await deletes(page, "beta");
  await page.keyboard.press("ArrowRight");
  await page.screenshot({ path: test.info().outputPath("alone-wide.png") });
  await resizeWindow(page, PHONE.width, PHONE.height);
  const dialog = confirmation(page);
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Terminate and remove" })).toBeFocused();
  // A sheet at the bottom, as high as what it says.
  await expect
    .poll(async () => {
      const at = await dialog.boundingBox();
      return at && [at.x, at.width, at.y + at.height, at.height < PHONE.height / 2];
    })
    .toEqual([0, PHONE.width, PHONE.height, true]);
  await page.screenshot({ path: test.info().outputPath("alone-phone.png") });
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  expect(await asked(page, "session_delete")).toEqual([]);
});

test("WSEL-11: a Delete that ended no session says why in the header @all", async ({ page, web }) => {
  await fed(page, web, beside());
  await tell(page, [news(row("alpha", { title: "alpha", delete_error: "Termination refused: busy" }))]);
  await expect(page.locator("#error")).toHaveText("Termination refused: busy");
});

test("WSEL-11: no on-screen keyboard comes up for a confirmation on a touch device", async ({ page, web }) => {
  await fed(page, web, beside(beta()));
  // A tap goes to whatever is on top.
  await expect(page.locator("#load-screen")).toBeHidden();
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  await touch.taps(await middle(page, "#strip-sessions"));
  await expect(page.locator("#list")).toBeVisible();
  // A phone with a keyboard of its own: without one the palette is the way.
  await page.getByRole("gridcell", { name: "beta" }).first().focus();
  await page.keyboard.press("Delete");
  await expect(confirmation(page)).toBeVisible();
  expect(await takesText(page)).toBe(false);
  await touch.taps(await middle(page, "#delete-cancel"));
  await expect(confirmation(page)).toBeHidden();
  await expect(page.locator("#list")).toBeVisible();
  expect(await takesText(page)).toBe(false);
  expect(await asked(page, "session_delete")).toEqual([]);
});

/** Lets frames pass until `page` shows the take control screen. */
async function takeControlScreen(page: Page, clocks: Clocks): Promise<void> {
  await drawing(clocks, "the take control screen", async () =>
    (await page.locator("#take-control").isVisible()) ? true : undefined,
  );
}

test("WSEL-11: each page whose session was deleted comes to its neighbour and takes it from nobody @all", async ({ page, context, web, clocks, used }) => {
  const kept = await Program.start(web, "Kept", used);
  await kept.writes("kept-text");
  const program = await shown(page, web, clocks, used);
  const other = await context.newPage();
  await other.goto(web.address);
  await signedIn(other);
  await choose(other, "Kept");
  await shows(other, clocks, "kept-text");

  await page.bringToFront();
  await deletes(page, program.session);
  await page.getByRole("button", { name: "Terminate and remove" }).click();
  await expect(sidebarRow(page, program.session)).toHaveCount(0);
  await web.deleted(program.session);
  // The page has the neighbour selected, and nothing of it.
  await takeControlScreen(page, clocks);
  await expect(sidebarRow(page, kept.session)).toHaveAttribute("aria-current", "true");
  await expect(sidebarRow(other, program.session)).toHaveCount(0);
  // The other page still has it, and types into it.
  await expect(other.locator("#take-control")).toBeHidden();
  await other.bringToFront();
  await other.locator("#terminal").click();
  await other.keyboard.type("a");
  await kept.gets("a");
});

test("WSEL-11, WLOSS-03: nothing is deleted from a page whose connection is lost @all", async ({ page, web }) => {
  const bar = page.locator("#lost");
  const dialog = confirmation(page);
  const confirm = page.locator("#delete-confirm");
  for (const has of ["delete-cancel", "delete-confirm"]) {
    await fed(page, web, beside(beta()));
    await deletes(page, "beta");
    await page.locator(`#${has}`).focus();
    await page.evaluate(() => ends());
    await expect(bar).toBeVisible();
    // It can be read and cancelled, and not confirmed. The keyboard stays in it.
    await expect(dialog).toBeVisible();
    await expect(confirm).toBeDisabled();
    await expect(page.locator("#delete-cancel")).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await expect(page.locator("#delete-cancel")).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(dialog).toBeHidden();
    // Another is not opened, from the sidebar or the sessions list: that is thrown away, which the bar says.
    await sidebarRow(page, "beta").focus();
    await expect(bar).toHaveClass("");
    await page.keyboard.press("Delete");
    await expect(bar).toHaveClass("flash");
    await expect(dialog).toBeHidden();
    await page.clock.runFor(600);
    await page.locator("#open-list").click();
    await page.keyboard.press("Delete");
    await expect(bar).toHaveClass("flash");
    await expect(dialog).toBeHidden();
    expect(await asked(page, "session_delete")).toEqual([]);
  }
});

test("WSEL-11: a confirmation that is open when the connection is lost does nothing later @all", async ({ page, web, clocks, used }) => {
  const program = await Program.start(web, "Fixture", used);
  await pair(page, web, clocks, used);
  await deletes(page, program.session);
  await page.keyboard.press("ArrowRight");
  await web.pause();
  await expect(page.locator("#delete-confirm")).toBeDisabled();
  await waits(page);
  await web.resume();
  // The page connects again, with the confirmation still open for its user.
  await page.locator("#lost-retry").click();
  await expect(page.locator("#lost")).toBeHidden();
  await expect(page.locator("#delete-confirm")).toBeEnabled();
  await page.locator("#delete-cancel").click();
  await expect(confirmation(page)).toBeHidden();
  await expect(sidebarRow(page, program.session)).not.toContainText("Terminating");
  // Its program runs, and takes what is typed.
  await program.writes("still here");
  await choose(page, "Fixture");
  await shows(page, clocks, "still here");
  await page.keyboard.type("a");
  await program.gets("a");
});
