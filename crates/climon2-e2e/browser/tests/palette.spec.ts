// WKEY-06 and the palette's half of WUI-06 at the Page layer (#1396): the
// command palette. Every expectation is written from those two rows, from
// resolutions #1137 (the palette), #916 and #1142 (the web view's own
// commands), and from the terminal monitor's strings. How the commands are
// ranked is the monitor library's, as its case file has it.
//
// The test feeds the page where it must know what the page is told and when.
// The last tests have a real web monitor and real sessions. The simulated
// finger is Chromium's alone: no real phone has a part in it.
import { readFileSync } from "node:fs";
import type { Page } from "@playwright/test";
import { composer } from "../composing";
import { shows } from "../drawn";
import { BINDINGS, PREFERENCES, SETUP, asked, fed, row, sessions, tell } from "../fed";
import { given, input } from "../given";
import { expect, test } from "../harness";
import { does, pastes } from "../input-method";
import { CONFIRMATION } from "../panels";
import { PHONE, Touch, middle, takesText } from "../phone";
import { Program } from "../program";
import { resizeWindow } from "../room";
import { shown } from "../shown";

type Cases = {
  ranking: { query: string; recent: string[]; ranked: { id: string; letters: number[] }[] }[];
  pasted: { pasted: string; limit: number; query: string }[];
};
const CASES: Cases = JSON.parse(readFileSync("../../climon2-monitor/key-and-search-cases.json", "utf8"));

const LIVE = { view: "live", control: "controlling", message: null, older_omitted: false };
const selection = (session: string, rest: object = {}) => ({ type: "selection", session, ...LIVE, ...rest });
const gone = (...names: string[]) => ({ type: "sessions", rows: [], gone: names, complete: true });

/** What cannot run while a live session is controlled here, as the web monitor says. */
const TAKES = { id: "session.take_control", reason: "Only on the take control screen" };
const NEVER = [
  { id: "exit", reason: "Close the page to leave: the web monitor goes on" },
  { id: "chrome.toggle", reason: "The web view has no chrome to turn off" },
];
const availability = (...commands: object[]) => ({ type: "availability", commands: [...NEVER, ...commands] });

/** Three sessions, of which `alpha` is selected. */
const THREE = [
  PREFERENCES,
  sessions(["alpha", "beta", "gamma"].map((title, order) => row(title, { title, order }))),
  selection("alpha"),
  availability(TAKES),
];

const field = (page: Page) => page.getByRole("combobox", { name: "Type a command" });
const dialog = (page: Page) => page.getByRole("dialog", { name: "Commands" });
const entry = (page: Page, name: string) => page.locator("#palette-rows").getByRole("option", { name });
const highlighted = (page: Page) => page.locator('#palette-rows [aria-selected="true"] .name');
const terminal = (page: Page) => page.getByRole("textbox", { name: "Terminal input" });

/** The entries, each with its command's ID, its name, what is said beside it, whether it can run, and the places of the letters that are marked. */
function entries(page: Page) {
  return page.locator("#palette-rows li").evaluateAll((items) =>
    items.map((item) => {
      const [name, beside] = item.children;
      const letters: number[] = [];
      let at = 0;
      for (const part of name.childNodes) {
        if (part.nodeName === "MARK") {
          letters.push(at);
        }
        at += part.textContent?.length ?? 0;
      }
      return {
        id: item.id.replace("command-", ""),
        name: name.textContent,
        beside: beside.textContent,
        runs: item.getAttribute("aria-disabled") === "false",
        letters,
      };
    }),
  );
}

/** Opens the palette by its key. */
async function opens(page: Page): Promise<void> {
  await page.keyboard.press("Control+p");
  await expect(field(page)).toBeFocused();
}

/** Has the palette find the command `name` alone or first, and chooses it with Enter. */
async function chooses(page: Page, name: string): Promise<void> {
  await field(page).fill(name);
  await expect(highlighted(page)).toHaveText(name);
  await page.keyboard.press("Enter");
}

test("WUI-06: the palette ranks the commands as the monitor library ranks them, and a paste is text @all", async ({ page, web }) => {
  await fed(page, web, THREE);
  await opens(page);
  const plain = CASES.ranking.filter(({ recent }) => recent.length === 0);
  expect(plain.length).toBeGreaterThan(5);
  for (const { query, ranked } of plain) {
    await field(page).fill(query);
    const found = await entries(page);
    const table = found.filter(({ id }) => !id.startsWith("web."));
    expect(table.map(({ id, letters }) => ({ id, letters })), JSON.stringify(query)).toEqual(ranked);
    await expect(page.locator("#palette-said")).toHaveText(found.length > 0 ? "" : "No command matches");
    // A changed query highlights the first.
    await expect(page.locator('#palette-rows [aria-selected="true"]')).toHaveCount(found.length > 0 ? 1 : 0);
    if (found.length > 0) {
      await expect(highlighted(page)).toHaveText(found[0].name as string);
    }
  }
  // An Enter with no command runs nothing.
  await field(page).fill("zzz");
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toBeVisible();

  // A paste is one line of text, whatever is in it: it runs nothing.
  for (const { pasted, query } of CASES.pasted.filter(({ limit }) => limit === 4096)) {
    await field(page).fill("");
    await pastes(page, pasted);
    await expect(field(page)).toHaveValue(query);
  }
  await field(page).fill("");
  await pastes(page, "next\nsession");
  await expect(highlighted(page)).toHaveText("Next session");
  await expect(dialog(page)).toBeVisible();
  // One that is too long changes nothing, and the page says so.
  await pastes(page, "x".repeat(4096));
  await expect(highlighted(page)).toHaveText("Next session");
  await expect(page.locator("#palette-said")).toHaveText("Search is limited to 4096 bytes");
  // An Enter that an input method took is the input method's.
  await field(page).fill("");
  await does(page, [{ compose: ["ne", "next session"] }, { key: "Enter", code: 229 }]);
  await expect(field(page)).toHaveValue("next session");
  await expect(dialog(page)).toBeVisible();
  expect(await asked(page, "session_select")).toEqual([]);
});

test("WUI-06: the commands that were run come first the next time, and the highlight stops at either end @all", async ({ page, web }) => {
  await fed(page, web, THREE);
  const first = async (count: number) => (await entries(page)).slice(0, count).map(({ name }) => name);
  await opens(page);
  expect(await first(3)).toEqual(["Command palette", "Direct keys mode", "Prefixed keys mode"]);
  await page.keyboard.press("ArrowUp");
  await expect(highlighted(page)).toHaveText("Command palette");
  await page.keyboard.press("ArrowDown");
  await expect(highlighted(page)).toHaveText("Direct keys mode");
  for (let turn = 0; turn < 9; turn += 1) {
    await page.keyboard.press("PageDown");
  }
  // The web view's own commands are the last.
  await expect(highlighted(page)).toHaveText("Settings");
  await expect(highlighted(page)).toBeInViewport();
  const active = await field(page).getAttribute("aria-activedescendant");
  await expect(page.locator(`[id="${active}"] .name`)).toHaveText("Settings");

  await chooses(page, "Next session");
  await opens(page);
  await expect(field(page)).toHaveValue("");
  await chooses(page, "Larger font");
  await opens(page);
  expect(await first(3)).toEqual(["Larger font", "Next session", "Command palette"]);
  // One that cannot run is not among them.
  await field(page).fill("exit");
  await page.keyboard.press("Enter");
  await field(page).fill("");
  expect(await first(3)).toEqual(["Larger font", "Next session", "Command palette"]);
});

test("WKEY-06: the palette names every command, its keys, and why one cannot run @all", async ({ page, web }, info) => {
  await given(page, web, "ready");
  await tell(page, [availability(TAKES)]);
  await terminal(page).focus();
  await opens(page);
  const listed = await entries(page);
  const named = new Map(listed.map((one) => [one.name, one]));
  expect(listed.slice(0, BINDINGS.commands.length).map(({ id }) => id)).toEqual(BINDINGS.commands.map(({ id }) => id));
  expect(listed.slice(BINDINGS.commands.length).map(({ name }) => name)).toEqual([
    ...["Compose", "Select and copy", "Smaller font", "Larger font", "Toggle screen reader mode", "Settings"],
  ]);
  expect(named.get("Command palette")).toMatchObject({ runs: true, beside: expect.stringMatching(/^Ctrl\+P/) });
  expect(named.get("Send prefix to session")).toMatchObject({ runs: true, beside: "Ctrl+5 then Ctrl+5" });
  for (const name of ["Focus next area", "Focus previous area"]) {
    expect(named.get(name)).toMatchObject({ runs: true, beside: expect.stringMatching(/^Ctrl\+5 then (Shift\+)?Tab/) });
  }
  const refused = [
    ["Exit the monitor", NEVER[0].reason],
    ["Toggle chrome", NEVER[1].reason],
    ["Take control", TAKES.reason],
    ["Toggle screen reader mode", "Not in the web view yet"],
  ];
  await page.screenshot({ path: info.outputPath("palette.png") });
  for (const [name, reason] of refused) {
    expect(named.get(name)).toMatchObject({ runs: false, beside: reason });
    // Neither Enter nor a click does anything, and the palette stays. Playwright clicks nothing that is disabled unless it is forced to.
    await field(page).fill(name);
    await expect(highlighted(page)).toHaveText(name);
    await page.keyboard.press("Enter");
    await entry(page, name).first().click({ force: true });
    await expect(dialog(page)).toBeVisible();
    await expect(field(page)).toBeFocused();
  }
  expect(await asked(page, "session_take_control")).toEqual([]);

  // The keys are named for the mode.
  await tell(page, [{ ...PREFERENCES, key_mode: "prefixed" }]);
  await field(page).fill("command palette");
  expect((await entries(page))[0].beside).toMatch(/^Ctrl\+5 then Ctrl\+P/);
  await page.keyboard.press("Escape");
  await expect(terminal(page)).toBeFocused();
  expect(await input(page)).toEqual([]);
});

test("WKEY-06: a command acts on the session that was the target when the palette opened, or not at all @all", async ({ page, web }) => {
  await fed(page, web, THREE);
  const confirmation = page.getByRole("dialog", { name: CONFIRMATION.name });
  const label = confirmation.locator("#delete-label");
  // The highlighted row of the sidebar is the target, and not the selected session.
  await page.locator('#sessions button[data-session="beta"]').focus();
  await opens(page);
  await chooses(page, "Delete session");
  await expect(label).toHaveText("beta");
  await page.keyboard.press("Escape");

  // The palette opens over the session, and another one is selected meanwhile.
  await terminal(page).focus();
  await opens(page);
  await tell(page, [selection("gamma")]);
  await chooses(page, "Delete session");
  await expect(label).toHaveText("alpha");
  await page.keyboard.press("Escape");

  // Its session is deleted meanwhile. The command does nothing to the one that is selected then.
  await terminal(page).focus();
  await opens(page);
  await field(page).fill("Delete session");
  await tell(page, [gone("gamma"), selection("alpha")]);
  const [found] = await entries(page);
  expect(found).toMatchObject({ name: "Delete session", runs: false, beside: "No session selected" });
  await page.keyboard.press("Enter");
  await entry(page, "Delete session").click({ force: true });
  await expect(dialog(page)).toBeVisible();
  await expect(confirmation).toBeHidden();
  expect(await asked(page, "session_delete")).toEqual([]);
});

test("WKEY-06: from the phone's sessions list a command is for the highlighted row", async ({ page, web }) => {
  await fed(page, web, THREE);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await page.keyboard.press("Control+g");
  await page.locator("#search").fill("gam");
  await expect(page.locator('#list-rows [aria-selected="true"]')).toHaveAttribute("data-session", "gamma");
  await page.getByRole("tab", { name: "Commands" }).click();
  await field(page).focus();
  // The drawers are not there in this layout.
  await field(page).fill("hide all drawers");
  expect((await entries(page))[0]).toMatchObject({ runs: false, beside: "Only in the wide layout" });
  await chooses(page, "Delete session");
  await expect(page.locator("#delete-label")).toHaveText("gamma");
});

test("WKEY-06: a key that is sent goes to the selected session, and the web view's own commands are there @all", async ({ page, web, clocks }) => {
  await given(page, web, "ready");
  // The session takes keys once it is drawn.
  await shows(page, clocks, "ready");
  await terminal(page).focus();
  await opens(page);
  await chooses(page, "Send prefix to session");
  await expect(terminal(page)).toBeFocused();
  await expect.poll(() => input(page)).toEqual(["input \x1d"]);
  // The next key is no command's.
  await opens(page);
  await chooses(page, "Send next key to session");
  await page.keyboard.press("Control+p");
  await expect.poll(() => input(page)).toEqual(["input \x1d", "input \x10"]);
  await expect(dialog(page)).toBeHidden();

  await opens(page);
  await chooses(page, "Compose");
  await expect(composer(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(composer(page)).toBeHidden();
  await opens(page);
  await chooses(page, "Select and copy");
  await expect(page.locator("#copy-panel")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("#copy-panel")).toBeHidden();
  await opens(page);
  await chooses(page, "Focus next area");
  await expect(page.locator("#sidebar :focus")).toHaveCount(1);
});

for (const [layout, size] of Object.entries({ wide: { width: 1280, height: 720 }, phone: PHONE })) {
  test(`the palette opens Settings in the ${layout} layout, with no touch @all`, async ({ page, web }) => {
    await fed(page, web, THREE);
    await resizeWindow(page, size.width, size.height);
    // In the narrow window neither of the buttons that open it shows.
    const button = page.getByRole("button", { name: "Settings", exact: true });
    await expect(button).toHaveCount(layout === "wide" ? 1 : 0);
    const settings = page.getByRole("dialog", { name: "Settings" });
    for (const from of [terminal(page), page.getByRole("button", { name: "Sessions" }).locator("visible=true").first()]) {
      await from.focus();
      await opens(page);
      await chooses(page, "Settings");
      await expect(dialog(page)).toBeHidden();
      await expect(settings).toBeVisible();
      await expect(page.locator("#tab-this-browser")).toBeFocused();
      await page.keyboard.press("Escape");
      await expect(settings).toBeHidden();
      await expect(from).toBeFocused();
    }
  });
}

test("the palette opens from the toolbar, from its hint and from the other tabs of its sheet @all", async ({ page, web }) => {
  const items = [{ item: "label" }, { item: "palette_hint" }];
  await fed(page, web, [{ ...SETUP, header_items: items, strip_items: items }, ...THREE]);
  await page.getByRole("button", { name: "Commands", exact: true }).click();
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Escape");

  const hint = page.locator("#header-items .palette_hint");
  await expect(hint).toHaveText("Ctrl+P: Commands");
  await terminal(page).focus();
  await hint.click();
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(terminal(page)).toBeFocused();
  await tell(page, [{ ...PREFERENCES, key_mode: "prefixed" }]);
  await expect(hint).toHaveText("Ctrl+5 then Ctrl+P: Commands");
  await tell(page, [PREFERENCES]);

  await resizeWindow(page, PHONE.width, PHONE.height);
  await expect(page.locator("#strip-items .palette_hint")).toHaveText("Ctrl+P: Commands");
  await page.locator("#strip-sessions").click();
  await page.getByRole("tab", { name: "Keys" }).click();
  await page.keyboard.press("Control+p");
  await expect(field(page)).toBeFocused();
  // From the search of the sessions list too, whose sheet it shares.
  await page.getByRole("tab", { name: "Sessions" }).click();
  await page.locator("#search").focus();
  await page.keyboard.press("Control+p");
  await expect(field(page)).toBeFocused();
});

test("the palette's key opens it from a text field, and a confirmation gives way to nothing @all", async ({ page, web }) => {
  await fed(page, web, THREE);
  await terminal(page).focus();
  await page.getByRole("button", { name: "Compose" }).click();
  await page.keyboard.type("a draft");
  await opens(page);
  await expect(composer(page)).toBeHidden();
  // The draft is kept, as by the composer's Cancel.
  await chooses(page, "Compose");
  await expect(page.locator("#compose-text")).toHaveValue("a draft");
  await page.keyboard.press("Escape");
  await expect(terminal(page)).toBeFocused();
  await opens(page);
  await chooses(page, "Delete session");
  await page.keyboard.press("Control+p");
  await expect(page.getByRole("dialog", { name: CONFIRMATION.name })).toBeVisible();
  await expect(field(page)).toBeHidden();
});

test("the palette shows twelve commands at most, and a finger runs one with no on-screen keyboard", async ({ page, web }, info) => {
  await fed(page, web, THREE);
  // A tap goes to whatever is on top.
  await expect(page.locator("#load-screen")).toBeHidden();
  await resizeWindow(page, 1280, 900);
  await opens(page);
  const { host, item } = await page.locator("#palette-rows").evaluate((host) => ({
    host: host.clientHeight,
    item: (host.firstElementChild as HTMLElement).offsetHeight,
  }));
  expect(host / item).toBe(12);
  await page.keyboard.press("Escape");

  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  await touch.taps(await middle(page, "#key-sessions"));
  await expect(page.getByRole("dialog", { name: "Sessions" })).toBeVisible();
  await touch.taps(await middle(page, "#tab-commands"));
  await expect(field(page)).toBeVisible();
  expect(await takesText(page)).toBe(false);
  await page.screenshot({ path: info.outputPath("phone.png") });
  await touch.taps(await middle(page, '[id="command-mode.prefixed"]'));
  await expect(dialog(page)).toBeHidden();
  expect(await asked(page, "preference_set")).toMatchObject([{ name: "key_mode", value: "prefixed" }]);
});

test("WKEY-06: a real session is taken back, and deleted, from the palette @all", async ({ page, web, clocks, used }) => {
  const other = await Program.start(web, "Other", used);
  await other.writes("other");
  const program = await shown(page, web, clocks, used);
  await opens(page);
  await field(page).fill("take control");
  await expect(entry(page, "Take control").first()).toContainText("Only on the take control screen");
  await page.keyboard.press("Escape");
  await expect(terminal(page)).toBeFocused();

  // Another web view takes the session.
  const second = await page.context().newPage();
  await second.goto(web.address);
  await second.locator("#sessions button", { hasText: "Fixture" }).click();
  await expect(page.locator("#take-control")).toBeVisible();
  await page.bringToFront();
  await page.keyboard.press("Control+p");
  await chooses(page, "Take control");
  await expect(second.locator("#take-control")).toBeVisible();
  await expect(page.locator("#take-control")).toBeHidden();
  await shows(page, clocks, "ready");
  await page.keyboard.type("a");
  await program.gets("a");
  await second.close();

  await opens(page);
  await chooses(page, "Delete session");
  await expect(page.locator("#delete-label")).toContainText("Fixture");
  await page.locator("#delete-confirm").click();
  await expect(page.locator("#sessions button", { hasText: "Fixture" })).toHaveCount(0);
  await web.deleted(program.session);
  await expect(page.locator("#sessions button", { hasText: "Other" })).toHaveCount(1);
});
