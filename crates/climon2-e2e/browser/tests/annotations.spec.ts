// WANN-01 to WANN-04, WANN-06 and WANN-12 at the Page layer (#1404): the
// annotations drawer of the wide layout. Every expectation is written from
// those rows, from resolution #1138 and from the owner's decisions on #1455.
//
// Where a session is resized, typed into or saved, the web monitor and its
// sessions are real. The other tests feed the page what a web monitor would
// tell it, so that an answer comes, late or as a failure, when the test says
// so. That the web monitor holds what it is sent to the limits is held at the
// Web layer (`tests/web_annotations.rs`).
import type { Locator, Page } from "@playwright/test";
import { drawer, error, field, heading, leavesWindow, revert, saves, top } from "../annotations";
import { choose, drawing, shows } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { type Clocks, expect, test } from "../harness";
import { does, pastes } from "../input-method";
import { signedIn } from "../pairing";
import { Program } from "../program";
import { keepsSize, long, resizesOnce } from "../resizing";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

const PREFIX = "Control+5";
const terminal = (page: Page) => page.locator("#terminal textarea");
const inSidebar = (page: Page, session: string) => page.locator(`#sessions [data-session="${session}"]`);

/** The message that `session` is selected and stands as `view`. */
const selection = (session: string | null, view = "live", control = "controlling") => ({ type: "selection", session, view, control, message: null, older_omitted: false });

/** The answer to the request `id`. */
const result = (id: unknown, error: object | null = null) => ({ type: "result", id, error });
const FAILED = { code: "unavailable", text: "Not connected" };

const ROWS = ["alpha", "beta", "gamma"].map((session, order) =>
  row(session, { title: `title ${session}`, name: `name ${session}`, note: `note ${session}`, order }),
);

/** Has `page` show `alpha` among three sessions, on a socket of the test's. */
async function stands(page: Page, web: WebMonitor): Promise<void> {
  await fed(page, web, [PREFERENCES, sessions(ROWS), selection("alpha")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await terminal(page).focus();
}

/** Opens the drawer on the note by its key, or on the name. */
async function opens(page: Page, name: "Name" | "Note" = "Name"): Promise<Locator> {
  if (name === "Name") {
    await page.keyboard.press("Control+e");
  } else {
    await page.keyboard.press(PREFIX);
    await page.keyboard.press("n");
  }
  await expect(field(page, name)).toBeFocused();
  return field(page, name);
}

/** Answers the last save, and tells what the session's row says then, as a web monitor does. */
async function stores(page: Page): Promise<void> {
  const { id, session, ...change } = (await saves(page)).at(-1) as Record<string, unknown>;
  const at = ROWS.find((one) => (one as { session: string }).session === session);
  await tell(page, [result(id), { type: "sessions", rows: [{ ...at, ...change }], gone: [], complete: true }]);
}

/** Lets frames pass until `ready`, which another program brings about. */
const until = (clocks: Clocks, what: string, ready: () => Promise<boolean>) =>
  drawing(clocks, what, async () => (await ready()) || undefined);

test("WANN-01: the drawer shortens the session, which stays live and is viewed only while it has the keyboard @all", async ({ page, web, clocks, used }) => {
  used.sessionText("deploys");
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await expect(page.locator("#load-screen")).toBeHidden();
  await page.keyboard.type("a");
  await program.gets("a");

  // Open, it takes its height from the session, once.
  const [before] = frames.sizes.slice(-1);
  await resizesOnce(page, clocks, frames, async () => void (await opens(page)));
  expect(frames.latest.columns).toBe(before.columns);
  expect(frames.latest.rows).toBeLessThan(before.rows);
  expect((await drawer(page).boundingBox())?.height).toBe(240);
  await expect(heading(page)).toHaveText("Fixture");
  expect(frames.presence).toBe("glanced");

  // What is typed is the field's, and the session goes on above it.
  await page.keyboard.type("deploys");
  await expect(field(page, "Name")).toHaveValue("deploys");
  await program.writes("\r\nstill live");
  await shows(page, clocks, "still live");
  expect(frames.requests.filter((type) => type !== "session_select")).toEqual([]);

  // A click in the session saves and moves the keyboard there. The program, which has the mouse, hears nothing of it.
  await program.writes("\x1b[?1000h\x1b[?1006h mouse");
  await shows(page, clocks, "mouse");
  await page.locator("#terminal").click({ position: { x: 200, y: 100 } });
  await expect(terminal(page)).toBeFocused();
  await expect.poll(() => frames.presence).toBe("viewed");
  await expect(drawer(page)).toBeVisible();
  await expect(inSidebar(page, program.session)).toContainText("deploys");
  await expect(heading(page)).toHaveText("deploys • Fixture");
  await page.keyboard.type("b");
  await program.gets("ab");
  await program.writes("\x1b[?1000l\x1b[?1006l");

  // The keyboard goes back into the drawer by its command, and Escape closes it, with one more size.
  await keepsSize(page, clocks, frames, async () => void (await opens(page, "Note")));
  await resizesOnce(page, clocks, frames, () => page.keyboard.press("Escape"));
  await expect(drawer(page)).toBeHidden();
  await expect(terminal(page)).toBeFocused();
  expect(frames.latest.rows).toBe(before.rows);
  await page.keyboard.type("c");
  await program.gets("abc");
});

test("WANN-01: losing control changes nothing in the drawer, whose keys stay its own @all", async ({ page, context, web, clocks, used }) => {
  used.sessionText("untied");
  await shown(page, web, clocks, used);
  await opens(page, "Note");
  await page.keyboard.type("un");
  const other = await context.newPage();
  await other.goto(web.address);
  await signedIn(other);
  await shows(other, clocks, "ready");
  await until(clocks, "the take control screen", () => page.locator("#take-control").isVisible());
  await page.bringToFront();
  await expect(field(page, "Note")).toBeFocused();
  // The take-control key is a letter here.
  await page.keyboard.type("tied");
  await expect(field(page, "Note")).toHaveValue("untied");
  await expect(page.locator("#take-control")).toBeVisible();
  await page.keyboard.press("Escape");
  await until(clocks, "the drawer to close", async () => !(await drawer(page).isVisible()));
  // It is stored, as the other web view is told.
  await other.bringToFront();
  await other.locator("#terminal textarea").focus();
  await opens(other, "Note");
  await expect(field(other, "Note")).toHaveValue("untied");
});

test("WANN-01: every command runs from a field, and every other key is the field's @all", async ({ page, web }) => {
  await stands(page, web);
  const name = await opens(page);
  await page.keyboard.press("End");
  await page.keyboard.type("x");
  // The palette covers the drawer: the field is saved first, and has the keyboard again.
  await page.keyboard.press("Control+p");
  await expect(page.getByRole("combobox", { name: "Type a command" })).toBeFocused();
  expect(await saves(page)).toMatchObject([{ session: "alpha", name: "name alphax" }]);
  await stores(page);
  await page.keyboard.press("Escape");
  await expect(name).toBeFocused();
  // One that it runs is run from the field.
  await page.keyboard.press("Control+p");
  await page.keyboard.type("Edit session note");
  await page.keyboard.press("Enter");
  await expect(field(page, "Note")).toBeFocused();
  // Rename moves to its field, by its key after the prefix too.
  await page.keyboard.press("Control+e");
  await expect(name).toBeFocused();
  // What no command has is text.
  await page.keyboard.press("End");
  await page.keyboard.type("Tt/+-");
  await expect(name).toHaveValue("name alphaxTt/+-");
  expect((await asked(page, "session_take_control")).length).toBe(0);
  // The areas go round: the session, the sidebar, the drawer.
  await page.keyboard.press(PREFIX);
  await page.keyboard.press("Tab");
  await expect(terminal(page)).toBeFocused();
  await page.keyboard.press(PREFIX);
  await page.keyboard.press("Tab");
  await expect(inSidebar(page, "alpha")).toBeFocused();
  await page.keyboard.press(PREFIX);
  await page.keyboard.press("Tab");
  await expect(name).toBeFocused();
  await page.keyboard.press(PREFIX);
  await page.keyboard.press("Shift+Tab");
  await expect(inSidebar(page, "alpha")).toBeFocused();
});

test("WANN-01: on a row that is not selected the drawer selects nothing, and closes, saving, when the keyboard leaves it @all", async ({ page, web }) => {
  await stands(page, web);
  const leaves: [string, () => Promise<unknown>][] = [
    ["a click in the session", () => page.locator("#terminal").click({ position: { x: 200, y: 100 } })],
    ["Tab past its end", () => page.keyboard.press("Shift+Tab").then(() => page.keyboard.press("Shift+Tab")).then(() => page.keyboard.press("Shift+Tab"))],
    ["another row", () => inSidebar(page, "gamma").focus()],
  ];
  for (const [at, [name, leave]] of leaves.entries()) {
    await test.step(name, async () => {
      await page.keyboard.press("Control+s");
      await inSidebar(page, "alpha").focus();
      await page.keyboard.press("ArrowDown");
      await expect(inSidebar(page, "beta")).toBeFocused();
      await opens(page);
      await expect(heading(page)).toHaveText("name beta • title beta");
      await page.keyboard.press("End");
      await page.keyboard.type(`${at}`);
      await leave();
      expect((await saves(page)).at(-1)).toMatchObject({ session: "beta", name: `name beta${at}` });
      await stores(page);
      await expect(drawer(page)).toBeHidden();
      await tell(page, [sessions(ROWS)]);
      await terminal(page).focus();
    });
  }
  // Escape brings the keyboard back to the row.
  await page.keyboard.press("Control+s");
  await page.keyboard.press("ArrowDown");
  await opens(page);
  await page.keyboard.press("Escape");
  await expect(inSidebar(page, "beta")).toBeFocused();
  // A panel over it is no way out of it.
  await opens(page);
  await page.keyboard.press("Control+p");
  await page.keyboard.press("Escape");
  await expect(field(page, "Name")).toBeFocused();
  expect(await asked(page, "session_select")).toEqual([]);
  expect(await saves(page)).toHaveLength(leaves.length);
});

/** Has the user go from `alpha` to `beta` by each way there is, and says where the keyboard is then, and whether the drawer stays. */
const SWITCHES: { name: string; goes: (page: Page) => Promise<unknown>; at: (page: Page) => Locator; stays: boolean }[] = [
  { name: "Next in the field", goes: (page) => page.keyboard.press("Alt+ArrowDown"), at: (page) => field(page, "Note"), stays: true },
  { name: "a click on a row", goes: (page) => inSidebar(page, "beta").click(), at: terminal, stays: true },
  {
    // The attention jump (#1397) goes the same way.
    name: "a jump by a toast",
    async goes(page) {
      const about = { kind: "attention", state: null, session: "beta", machine: null, text: "beta", detail: null, remaining_ms: 3000 };
      await tell(page, [{ type: "toast", toast: { id: 1, ...about } }]);
      await page.locator("#toast-go").click();
      await tell(page, [{ type: "toast", toast: null }]);
    },
    at: terminal,
    stays: false,
  },
];

for (const { name, goes, at, stays } of SWITCHES) {
  test(`WANN-02: the field is saved and the drawer goes with the selection, by ${name} @all`, async ({ page, web }) => {
    await stands(page, web);
    const note = await opens(page, "Note");
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.type("draft");
    await goes(page);
    // The session is asked for at once, and first: a save that is slow or fails holds up nothing.
    const order = await page.evaluate(() => sent.map((one) => JSON.parse(one).type).filter((type) => type === "session_select" || type === "annotations_set"));
    expect(order[0]).toBe("session_select");
    expect(await asked(page, "session_select")).toMatchObject([{ session: "beta" }]);
    await tell(page, [selection("beta")]);
    expect(await saves(page)).toMatchObject([{ session: "alpha", note: "draft" }]);
    await expect(page.locator("#label")).toHaveText("name beta • title beta");
    await stores(page);
    if (stays) {
      await expect(heading(page)).toHaveText("name beta • title beta");
      await expect(note).toHaveValue("note beta");
    } else {
      await expect(drawer(page)).toBeHidden();
    }
    await expect(at(page)).toBeFocused();
    expect(await saves(page)).toHaveLength(1);
  });

  test(`WANN-02: after a save that fails the session is another and the drawer keeps the draft until it is settled, by ${name} @all`, async ({ page, web }) => {
    await stands(page, web);
    const note = await opens(page, "Note");
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.type("draft");
    await goes(page);
    await tell(page, [selection("beta")]);
    // The session above has changed before the answer.
    await expect(page.locator("#label")).toHaveText("name beta • title beta");
    const [{ id }] = await saves(page);
    await tell(page, [result(id, FAILED)]);
    await expect(error(page)).toHaveText("Note not saved: Not connected");
    await expect(heading(page)).toHaveText("name alpha • title alpha");
    await expect(note).toHaveValue("draft");
    await expect(at(page)).toBeFocused();
    await expect(page.locator("#label")).toHaveText("name beta • title beta");
    // The user goes back to it and gives the draft up. Then it follows.
    await note.focus();
    await page.keyboard.press("Control+r");
    await expect(heading(page)).toHaveText("name beta • title beta");
    await expect(note).toHaveValue("note beta");
    await expect(error(page)).toBeHidden();
    expect(await saves(page)).toHaveLength(1);
  });
}

test("WANN-03: the height is dragged within its limits, resizes the session once and is remembered, and the drawer opens closed @all", async ({ page, context, web, clocks, used }) => {
  const frames = new Frames(page);
  await shown(page, web, clocks, used);
  await expect(page.locator("#load-screen")).toBeHidden();
  await resizesOnce(page, clocks, frames, async () => void (await opens(page)));
  const height = async (of = page) => Math.round((await drawer(of).boundingBox())?.height ?? 0);
  const half = (await page.evaluate(() => innerHeight)) / 2;
  const drags = async (to: number, seen: number) => {
    const from = await top(page);
    await page.mouse.move(700, from);
    await page.mouse.down();
    const sizes = frames.sizes.length;
    for (const y of [(from + to) / 2, to]) {
      await page.mouse.move(700, y);
      await long(page, clocks);
    }
    expect(await height()).toBe(seen);
    expect(frames.sizes.length, "no size while the user holds the edge").toBe(sizes);
    await page.mouse.up();
  };
  await resizesOnce(page, clocks, frames, () => drags(5, half));
  await resizesOnce(page, clocks, frames, () => drags(half * 2 - 5, 180));
  await resizesOnce(page, clocks, frames, () => drags(half * 2 - 300, 300));
  // The field keeps the keyboard while the edge is dragged.
  await expect(field(page, "Name")).toBeFocused();
  // The edge moves by the keyboard too.
  await page.getByRole("separator", { name: "Height of the annotations" }).focus();
  await resizesOnce(page, clocks, frames, () => page.keyboard.press("ArrowUp"));
  expect(await height()).toBe(316);
  await resizesOnce(page, clocks, frames, () => page.keyboard.press("ArrowDown"));

  // Every web view has that height, and none has the drawer open by itself.
  const other = await context.newPage();
  for (const [view, goes] of [[page, () => page.reload()], [other, () => other.goto(web.address)]] as const) {
    await view.bringToFront();
    await goes();
    await signedIn(view);
    await shows(view, clocks, "ready");
    await expect(drawer(view)).toBeHidden();
    await view.locator("#terminal textarea").focus();
    await opens(view);
    expect(await height(view)).toBe(300);
  }
});

test("WANN-04: a changed field is saved alone, by every way out of it, and there is no Save button @all", async ({ page, web }) => {
  await stands(page, web);
  const ways: { name: string; leave: () => Promise<unknown>; closes?: boolean }[] = [
    { name: "Enter", leave: () => page.keyboard.press("Enter") },
    { name: "Tab", leave: () => page.keyboard.press("Tab") },
    { name: "a click in the other field", leave: () => field(page, "Note").click() },
    { name: "a click in the session", leave: () => page.locator("#terminal").click({ position: { x: 200, y: 100 } }) },
    { name: "Open sessions drawer", leave: () => page.keyboard.press("Control+s") },
    { name: "a panel", leave: () => page.locator("#settings").click() },
    { name: "Escape", leave: () => page.keyboard.press("Escape"), closes: true },
    { name: "its button", leave: () => page.getByRole("button", { name: "Close annotations" }).click(), closes: true },
    { name: "Hide all drawers", leave: () => page.keyboard.press("Control+o"), closes: true },
  ];
  for (const [at, { name, leave, closes = false }] of ways.entries()) {
    await test.step(name, async () => {
      const input = await opens(page);
      await expect(drawer(page).getByRole("button", { name: /save/i })).toHaveCount(0);
      await input.fill(`text ${at}`);
      expect(await saves(page)).toHaveLength(at);
      await leave();
      expect((await saves(page)).slice(at)).toEqual([{ id: expect.any(Number), session: "alpha", name: `text ${at}` }]);
      await stores(page);
      await (closes ? expect(drawer(page)).toBeHidden() : expect(drawer(page)).toBeVisible());
      if (name === "a panel") {
        await page.keyboard.press("Escape");
        await expect(field(page, "Name")).toBeFocused();
      }
      await terminal(page).focus();
      expect(await saves(page)).toHaveLength(at + 1);
    });
  }
  // Hide all drawers hid the others too. The drawer brings them back.
  await expect(page.locator("#sidebar")).toBeHidden();
  const note = await opens(page, "Note");
  await expect(page.locator("#sidebar")).toBeVisible();
  // Enter in the note is a new line. A field that is left as it was sends nothing, and an empty one is unset.
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  await expect(note).toHaveValue("note alpha\n");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Escape");
  await expect(drawer(page)).toBeHidden();
  expect(await saves(page)).toHaveLength(ways.length);
  await opens(page, "Note");
  await note.fill("");
  await page.keyboard.press("Escape");
  expect((await saves(page)).at(-1)).toMatchObject({ session: "alpha", note: null });
});

test("WANN-04: leaving the window sends nothing, and Revert restores the stored value, by its key and its button @all", async ({ page, web }) => {
  await stands(page, web);
  const name = await opens(page);
  await expect(revert(page)).toHaveCount(0);
  await name.fill("draft");
  await leavesWindow(page);
  expect(await saves(page)).toEqual([]);
  await expect(name).toHaveValue("draft");
  await page.keyboard.press("Control+r");
  await expect(name).toHaveValue("name alpha");
  await expect(revert(page)).toHaveCount(0);

  // It stands beside the field that has the keyboard, and leaves it there.
  await name.fill("draft");
  await revert(page).click();
  await expect(name).toHaveValue("name alpha");
  await expect(name).toBeFocused();
  // What is stored by now, and not what was there as the field got the keyboard.
  await tell(page, [{ type: "sessions", rows: [{ ...ROWS[0], name: "elsewhere" }], gone: [], complete: true }]);
  await name.fill("draft");
  await page.keyboard.press("Control+r");
  await expect(name).toHaveValue("elsewhere");
  await page.keyboard.press("Escape");
  expect(await saves(page)).toEqual([]);
});

test("a draft stays while the connection is lost, nothing is sent, and the bar flashes @all", async ({ page, web }) => {
  await stands(page, web);
  const name = await opens(page);
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
  await name.fill("draft");
  await page.keyboard.press("Escape");
  await expect(name).toBeFocused();
  await expect(name).toHaveValue("draft");
  expect(await saves(page)).toEqual([]);
  // With nothing to lose it closes.
  await page.keyboard.press("Control+r");
  await page.keyboard.press("Escape");
  await expect(drawer(page)).toBeHidden();
});

test("WANN-06: the page holds a name to 64 characters and a note to 4,096 bytes, and says nothing of it @all", async ({ page, web }) => {
  await stands(page, web);
  const emoji = "\u{1f600}";
  for (const [name, full, one] of [
    ["Name", emoji.repeat(63), "n"],
    ["Note", emoji.repeat(1023) + "abc", "n"],
  ] as const) {
    await test.step(name, async () => {
      const input = await opens(page, name);
      // A key fills it, and the next one is ignored.
      await input.fill(full);
      await page.keyboard.press("End");
      await page.keyboard.type(one);
      await expect(input).toHaveValue(full + one);
      await page.keyboard.type("x");
      await expect(input).toHaveValue(full + one);
      // An input method's text that does not fit is ignored whole, once it is done.
      await page.keyboard.press("Backspace");
      await does(page, [{ compose: ["に", "にほ"] }]);
      await expect(input).toHaveValue(full);
      await does(page, [{ compose: ["x", "n"] }]);
      await expect(input).toHaveValue(full + one);
      // A paste is cut to what fits, on whole characters.
      await page.keyboard.press("Backspace");
      await pastes(page, `${one}${emoji}`);
      await expect(input).toHaveValue(full + one);
      // An edit in the middle leaves the cursor there.
      await input.evaluate((input: HTMLInputElement) => input.setSelectionRange(0, 0));
      await page.keyboard.type("x");
      expect(await input.evaluate((input: HTMLInputElement) => input.selectionStart)).toBe(0);
      await expect(error(page)).toBeHidden();
      await expect(page.locator("#said")).toBeEmpty();
      await page.keyboard.press("Escape");
      expect((await saves(page)).at(-1)).toMatchObject({ session: "alpha", [name.toLowerCase()]: full + one });
      await stores(page);
      await tell(page, [sessions(ROWS)]);
    });
  }
});

test("WANN-06: a paste is cleaned of its control characters, and a name of its lines @all", async ({ page, web }) => {
  await stands(page, web);
  const pasted = "one\r\ntwo\rthree\tfour\u0000\u001b\u0085";
  for (const [name, value] of [
    ["Name", "one two three four"],
    ["Note", "one\ntwo\nthree\tfour"],
  ] as const) {
    const input = await opens(page, name);
    await input.fill("");
    await pastes(page, pasted);
    await expect(input).toHaveValue(value);
    await page.keyboard.press("Escape");
    expect((await saves(page)).at(-1)).toMatchObject({ [name.toLowerCase()]: value });
    await stores(page);
  }
});

test("WANN-06: what was typed and pasted is stored whole, up to both limits @all", async ({ page, web, clocks, used }) => {
  const [name, note] = [`w${"é".repeat(63)}`, `${"n".repeat(4094)}é`];
  used.sessionText(name);
  used.sessionText(note);
  await shown(page, web, clocks, used);
  await opens(page);
  await pastes(page, `${name}over`);
  await page.keyboard.press("Enter");
  await pastes(page, `${note}over`);
  await page.keyboard.press("Escape");
  await until(clocks, "the drawer to close", async () => !(await drawer(page).isVisible()));
  await page.reload();
  await signedIn(page);
  await shows(page, clocks, "ready");
  await terminal(page).focus();
  await opens(page);
  await expect(field(page, "Name")).toHaveValue(name);
  await expect(field(page, "Note")).toHaveValue(note);
});

test("WANN-12: every field that the user types into asks the browser not to remember, suggest, correct or spell-check @all", async ({ page, web }) => {
  await stands(page, web);
  const own = { id: "5f2c91ab", name: "Chrome, Linux", address: "http://localhost:7280", paired: 1, last_used: 1, views: 1, since: 1 };
  await tell(page, [{ type: "browsers", browsers: [{ ...own, notifications: false, notifications_working: false, notifications_ended: false, hide_names: false }], passkeys: [] }]);
  // The field of a browser's new name is there once it is asked for.
  await page.locator("#settings").click();
  await page.locator("#browser-rename").click();
  const fields = await page.evaluate(() =>
    [...document.querySelectorAll("textarea, input:not([type=checkbox])")].map((field) => ({
      field: field.id || field.getAttribute("aria-label"),
      asks: ["autocomplete", "autocorrect", "spellcheck"].map((name) => field.getAttribute(name)),
    })),
  );
  const named = fields.map(({ field }) => field);
  for (const field of ["annotations-name", "annotations-note", "compose-text", "search", "palette-search", "pair-name", "passkey-name", "New name", "Terminal input"]) {
    expect(named).toContain(field);
  }
  for (const { field, asks } of fields) {
    expect(asks, `${field}`).toEqual(["off", "off", "false"]);
  }
});
