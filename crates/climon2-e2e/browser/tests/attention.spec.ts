// WKEY-07 and WUI-14 at the Page layer (#1397): the attention jump, and the
// count of sessions that need attention in the page's title. Every
// expectation is written from those rows, from resolution #1137, from the
// owner's decision on #1455 for the title, and from the web view protocol's
// page for `attention_jump`.
//
// Where the newest attention decides, the web monitor and its sessions are
// real. The other tests feed the page what a web monitor would tell it, so
// that the answer to a jump comes when the test says so. Which session is the
// newest is the monitor library's to say, and is held in its own crate and at
// the Web layer (`tests/web_jump.rs`).
import type { Locator, Page } from "@playwright/test";
import { drawer, field as annotation, saves } from "../annotations";
import { composer, composes, field } from "../composing";
import { drawing, shows } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { expect, test } from "../harness";
import { CONFIRMATION, PANELS, confirms, opens } from "../panels";
import { PHONE } from "../phone";
import { Program } from "../program";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

const JUMP = "Control+f";
const WIDE = { width: 1280, height: 720 };
const NONE = "No sessions need attention";
const REFUSED = { code: "unavailable", text: NONE };

const terminal = (page: Page) => page.locator("#terminal textarea");
const said = (page: Page) => page.locator("#said");
const confirmation = (page: Page) => page.getByRole("dialog", { name: CONFIRMATION.name });
const inSidebar = (page: Page, session: string) => page.locator(`#sessions [data-session="${session}"]`);

const NEEDS = { state: "needs_attention", letter: "N", status: "Needs attention" };
const selection = (session: string) => ({ type: "selection", session, view: "live", control: "controlling", message: null, older_omitted: false });
/** The message that `attention` connected sessions need attention. */
const monitor = (attention: number) => ({ type: "monitor", starting: null, discovery_error: null, attention });
const ROWS = [row("alpha", { title: "alpha", order: 0 }), row("beta", { title: "beta", order: 1, ...NEEDS }), row("gamma", { title: "gamma", order: 2 })];

/** Has `page` show `alpha` among three sessions, on a socket of the test's. */
async function stands(page: Page, web: WebMonitor): Promise<void> {
  await fed(page, web, [PREFERENCES, monitor(1), sessions(ROWS), selection("alpha")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await terminal(page).focus();
}

/** Has the page ask for one jump more by `press`, and returns the request's number. */
async function jumps(page: Page, press = () => page.keyboard.press(JUMP)): Promise<unknown> {
  const before = (await asked(page, "attention_jump")).length;
  await press();
  const requests = await asked(page, "attention_jump");
  expect(requests).toHaveLength(before + 1);
  const { id, ...rest } = requests[before];
  expect(rest).toEqual({ type: "attention_jump" });
  return id;
}

/** Answers the jump `id` with `error`, or as one that went to `beta`. */
async function answers(page: Page, id: unknown, error: object | null = null): Promise<void> {
  await tell(page, [{ type: "result", id, error }, ...(error ? [] : [selection("beta")])]);
}

/** Whether a user sees `line`, with nothing over it. */
function seen(line: Locator): Promise<boolean> {
  return line.evaluate((line) => {
    const { left, top, width, height } = line.getBoundingClientRect();
    // It takes no click, so the browser finds what is under it.
    (line as HTMLElement).style.pointerEvents = "auto";
    const found = document.elementFromPoint(left + width / 2, top + height / 2);
    (line as HTMLElement).style.pointerEvents = "";
    return found === line;
  });
}

/** What the user is in, and how it is seen that they are there still. */
type Place = { name: string; opens: (page: Page) => Promise<unknown>; open: (page: Page) => Locator; phone?: true };

const PLACES: Place[] = [
  { name: "the sidebar", opens: (page) => page.keyboard.press("Control+s"), open: (page) => page.locator("#sidebar :focus") },
  { name: "the composer", opens: composes, open: composer },
  { name: "the select and copy panel", opens: (page) => page.locator("#copy").click(), open: (page) => page.locator("#copy-panel") },
  {
    name: "a confirmation over the session",
    async opens(page) {
      await inSidebar(page, "gamma").focus();
      await page.keyboard.press("Delete");
    },
    open: confirmation,
  },
  { name: "a confirmation over the sessions list", opens: (page) => confirms(page, "gamma", WIDE), open: confirmation },
  { name: "a confirmation over the sheet of a phone", opens: (page) => confirms(page, "gamma", PHONE), open: confirmation, phone: true },
  ...PANELS.filter(({ passkeys }) => !passkeys).map(
    (panel): Place => ({ name: `the panel ${panel.name}`, opens: (page) => opens(page, panel, WIDE), open: (page) => page.locator(panel.dialog) }),
  ),
];

for (const place of PLACES) {
  test(`WKEY-07: the jump leaves ${place.name} for the session, and with none changes nothing @all`, async ({ page, web }) => {
    await stands(page, web);
    await place.opens(page);
    await expect(place.open(page)).toBeVisible();

    // With none it says so, where the user sees it, and they are where they were.
    const none = await jumps(page);
    await expect(place.open(page)).toBeVisible();
    await answers(page, none, REFUSED);
    await expect(said(page)).toHaveText(NONE);
    expect(await seen(said(page))).toBe(true);
    await expect(place.open(page)).toBeVisible();

    // The web monitor may go to a session or to none: nothing closes before it says so.
    const there = await jumps(page);
    await expect(place.open(page)).toBeVisible();
    await answers(page, there);
    await expect(place.open(page)).toBeHidden();
    await expect(page.locator("#scrim")).toBeHidden();
    await expect(terminal(page)).toBeFocused();
    await expect(inSidebar(page, "beta")).toHaveAttribute("aria-current", "true");

    // The web monitor chose, and the page did not. A confirmation was not answered.
    expect(await asked(page, "session_select")).toEqual([]);
    expect(await asked(page, "session_delete")).toEqual([]);
  });
}

test("WKEY-07: the jump keeps the composer's draft @all", async ({ page, web }) => {
  await stands(page, web);
  await composes(page);
  await page.keyboard.type("a draft");
  await answers(page, await jumps(page), REFUSED);
  await expect(field(page)).toBeFocused();
  // What is typed until the answer comes is the draft's too.
  const id = await jumps(page);
  await page.keyboard.type(" of mine");
  await answers(page, id);
  await expect(composer(page)).toBeHidden();
  await composes(page);
  await expect(field(page)).toHaveValue("a draft of mine");
});

test("WKEY-07: the jump saves a field of the annotations drawer, and closes it @all", async ({ page, web }) => {
  await stands(page, web);
  await page.keyboard.press("Control+e");
  await expect(annotation(page, "Name")).toBeFocused();
  await page.keyboard.type("draft");
  await answers(page, await jumps(page), REFUSED);
  await expect(annotation(page, "Name")).toBeFocused();
  expect(await saves(page)).toEqual([]);
  await answers(page, await jumps(page));
  await expect(terminal(page)).toBeFocused();
  // It is there until its text is saved.
  const saved = await saves(page);
  expect(saved).toMatchObject([{ session: "alpha", name: "draft" }]);
  await expect(drawer(page)).toBeVisible();
  await tell(page, [{ type: "result", id: saved[0].id, error: null }]);
  await expect(drawer(page)).toBeHidden();
});

test("WKEY-07: the jump runs from the palette and after the prefix, and once for a key that is held @all", async ({ page, web }) => {
  await stands(page, web);
  await page.keyboard.press("Control+p");
  await page.keyboard.type("Jump to session");
  await answers(page, await jumps(page, () => page.keyboard.press("Enter")));
  await expect(terminal(page)).toBeFocused();

  await jumps(page, async () => {
    await page.keyboard.down("Control");
    for (let time = 0; time < 4; time += 1) {
      await page.keyboard.down("f");
    }
    await page.keyboard.up("f");
    await page.keyboard.up("Control");
  });

  await tell(page, [{ ...PREFERENCES, key_mode: "prefixed" }]);
  await composes(page);
  await page.keyboard.press("Control+5");
  await answers(page, await jumps(page));
  await expect(composer(page)).toBeHidden();
  await expect(terminal(page)).toBeFocused();
});

test("WKEY-07: under the dialog of a pairing the key does nothing, and a lost connection keeps the panel @all", async ({ page, web }) => {
  await stands(page, web);
  const pairing = { state: "code", address: "http://localhost:7280", code: "7KQ2MZ4T", expires_ms: 120_000 };
  await tell(page, [{ type: "pairing", pairing }]);
  await expect(page.locator("#pair-panel")).toBeVisible();
  await page.keyboard.press(JUMP);
  await expect(page.locator("#pair-panel")).toBeVisible();
  await tell(page, [{ type: "pairing", pairing: null }]);
  await expect(page.locator("#pair-panel")).toBeHidden();

  await composes(page);
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
  await page.keyboard.press(JUMP);
  await expect(page.locator("#lost")).toHaveClass("flash");
  await expect(composer(page)).toBeVisible();
  expect(await asked(page, "attention_jump")).toEqual([]);
});

test("WUI-14: the title counts what the web monitor counts, and holds no text of a session @all", async ({ page, web }) => {
  await page.goto(web.address);
  await page.getByRole("heading", { name: "Pair this browser" }).waitFor();
  await expect(page).toHaveTitle("🔗 climon2");
  const secret = { title: "secret title", name: "secret name", note: "secret note" };
  const remote = row("gamma", { ...secret, ...NEEDS, machine: "laptop", order: 2 });
  // One that is not connected needs nothing now, whatever its row says. The web monitor's count is the page's.
  await fed(page, web, [PREFERENCES, monitor(0), sessions([row("alpha", { ...secret, order: 0 }), remote]), selection("alpha")]);
  await expect(inSidebar(page, "gamma")).toBeVisible();
  await expect(page).toHaveTitle("🔗 climon2");
  for (const [count, title] of [
    [1, "🔗 climon2 (1)"],
    [12, "🔗 climon2 (12)"],
    [2, "🔗 climon2 (2)"],
    [0, "🔗 climon2"],
  ] as const) {
    await tell(page, [monitor(count)]);
    await expect(page).toHaveTitle(title);
  }
  // Nor does it for the session that is shown, or in a panel.
  await tell(page, [monitor(1), selection("gamma")]);
  await composes(page);
  await expect(page).toHaveTitle("🔗 climon2 (1)");
});

test("WKEY-07, WUI-14: with real sessions the jump goes to the newest attention there is then, until none is left, and the title counts them @all", async ({ page, web, clocks, used }) => {
  used.sessionText("a draft");
  const frames = new Frames(page);
  const fixture = await shown(page, web, clocks, used);
  await expect(page.locator("#load-screen")).toBeHidden();
  // Nothing moves the clocks of the sessions, so the one that is to ask last has a later one.
  const [amber, beryl] = [await Program.start(web, "Amber", used, 1000), await Program.start(web, "Beryl", used)];
  for (const program of [amber, beryl]) {
    await program.writes(`${program.title} drawn`);
    await expect(inSidebar(page, program.session)).toContainText(program.title);
  }
  const raises = async (program: Program, count: number) => {
    await program.writes("\x1b]7501;state=idle\x1b\\");
    await expect.poll(() => frames.states[program.session]).toBe("needs_attention");
    await expect(page).toHaveTitle(`🔗 climon2 (${count})`);
  };
  await expect(page).toHaveTitle("🔗 climon2");
  await raises(beryl, 1);
  await composes(page);
  await page.keyboard.type("a draft");
  // Newer attention, raised just before.
  await raises(amber, 2);

  for (const [program, title] of [
    [amber, "🔗 climon2 (1)"],
    [beryl, "🔗 climon2"],
  ] as const) {
    await page.keyboard.press(JUMP);
    await expect(inSidebar(page, program.session)).toHaveAttribute("aria-current", "true");
    await expect(composer(page)).toBeHidden();
    await expect(terminal(page)).toBeFocused();
    await shows(page, clocks, `${program.title} drawn`);
    // It is viewed once no toast of the other lies over it, which acknowledges it.
    await drawing(clocks, "the attention to be acknowledged", async () => frames.states[program.session] === "acknowledged" || undefined);
    await expect(page).toHaveTitle(title);
  }

  // None is left. The session that is shown stays, and what is typed goes to it.
  await page.keyboard.press(JUMP);
  await expect(said(page)).toHaveText(NONE);
  await expect(inSidebar(page, beryl.session)).toHaveAttribute("aria-current", "true");
  await page.keyboard.type("x");
  await beryl.gets("x");
  expect([await fixture.got(), await amber.got()]).toEqual(["", ""]);
  await composes(page);
  await expect(field(page)).toHaveValue("a draft");
});
