// The rows of the sessions list and its search (#1342). The test feeds the
// page where it must show every status, and rows that move, come and go at a
// moment the test chooses. Real sessions are searched and switched to by the
// keyboard alone at the end.
import { readFileSync } from "node:fs";
import type { Page } from "@playwright/test";
import { shows } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { does, pastes } from "../input-method";
import { Program } from "../program";
import { shown } from "../shown";

const LONG = "a very long title that goes on, past every edge there is, as a build does with its arguments";
/** The ground of a row, plain, and of a pill that is text alone. */
const PANEL = "rgb(28, 31, 38)";
const [YELLOW, CYAN, GREEN, WHITE, RED, BRIGHT_BLACK, MAGENTA] = [
  "rgb(27, 21, 3)", // Dark, on its yellow.
  "rgb(107, 184, 194)",
  "rgb(143, 182, 130)",
  "rgb(200, 204, 214)",
  "rgb(213, 139, 145)",
  "rgb(141, 148, 163)",
  "rgb(199, 149, 218)",
];

/** Each status with its word, and the colours of its pill, after the acceptance document's table. */
const STATUSES: [status: string, state: string, ink: string, ground?: string][] = [
  ["Needs attention", "needs_attention", YELLOW, "rgb(217, 180, 95)"],
  ["Acknowledged", "acknowledged", CYAN],
  ["Running", "running", "rgb(166, 211, 160)", "rgb(34, 61, 39)"],
  ["Idle", "idle", WHITE],
  ["Failed (exit 143)", "failed_exit", RED],
  ["Failed (signal 9)", "failed_signal", RED],
  ["Succeeded", "succeeded", GREEN],
  ["Starting", "starting", BRIGHT_BLACK],
  ["Awaiting resources", "awaiting_resources", BRIGHT_BLACK],
  ["Unavailable", "unavailable", RED],
  ["Disconnected", "disconnected", WHITE],
  ["Link lost", "link_lost", RED],
  ["Disconnected", "link_disconnected", WHITE],
  ["Dialling", "dialling", WHITE],
  ["On hold", "on_hold", BRIGHT_BLACK],
  ["Relay full", "relay_full", BRIGHT_BLACK],
  ["Upgrade", "upgrade", MAGENTA],
  ["Terminating", "terminating", RED],
  ["Removing", "removing", BRIGHT_BLACK],
];

/** What sets one session apart from the next: a name, a title, a colour and a machine, or none. */
const SESSIONS: { name?: string; title?: string; colour?: string; machine?: string }[] = [
  { name: "api", title: "vim", colour: "bright-blue" },
  { title: LONG, machine: "laptop" },
  { name: "n".repeat(64), title: LONG, colour: "black", machine: "m".repeat(64) },
  {},
];

function selection(session: string | null): object {
  const live = { view: "live", control: "controlling", message: null, older_omitted: false };
  return { type: "selection", session, ...live };
}

/** The titles of the rows of the list `selector`, in order. */
function titles(page: Page, selector: string): Promise<string[]> {
  return page.locator(`${selector} li button`).evaluateAll((rows) =>
    rows.map((row) => String(row.getAttribute("title")).split("\n")[0]),
  );
}

/** The rows of sessions that are titled `names`, in that order. */
function titled(...names: string[]): object[] {
  return names.map((title, order) => row(title, { title, order }));
}

/** The rows of the page's lists that are highlighted. */
const HIGHLIGHTED = '#list-rows [aria-selected="true"]';

test("WUI-05: every status is a pill in its colours, in rows of one height and in the monitor's order @all", async ({ page, web }) => {
  const rows = STATUSES.map(([status, state], order) =>
    row(`${100 - order}`, { status, state, order, ...SESSIONS[order % SESSIONS.length] }),
  );
  // They come in another order than the monitor's.
  await fed(page, web, [PREFERENCES, sessions([...rows].reverse())]);
  const wide = async (sidebar_width: number) => {
    await tell(page, [{ ...PREFERENCES, sidebar_width }]);
    await expect(page.locator("#sidebar")).toHaveCSS("width", `${sidebar_width}px`);
  };
  for (const list of ["#sessions", "#list-rows"]) {
    if (list === "#list-rows") {
      await page.keyboard.press("Control+g");
    }
    const pills = page.locator(`${list} .status`);
    await expect(pills).toHaveText(STATUSES.map(([status]) => status));
    for (const [at, [status, , ink, ground = PANEL]] of STATUSES.entries()) {
      await expect(pills.nth(at), status).toHaveCSS("color", ink);
      await expect(pills.nth(at), status).toHaveCSS("background-color", ground);
    }
    for (const width of list === "#sessions" ? [160, 250, 500] : [250]) {
      await wide(width);
      const drawn = await page.locator(`${list} li`).evaluateAll((rows) =>
        rows.map((row) => {
          const { height, right } = row.getBoundingClientRect();
          const inside = [...row.querySelectorAll("bdi")].every(
            (cell) => cell.getBoundingClientRect().right <= right,
          );
          return { height, inside };
        }),
      );
      const height = list === "#sessions" ? 60 : 34;
      expect(drawn, `${list} ${width}`).toEqual(STATUSES.map(() => ({ height, inside: true })));
    }
  }
  // Where a remote session is, and that it is remote, is said beside it.
  const cells = (kind: string) => page.locator(`#list-rows .${kind}`).allTextContents();
  const each = (text: (session: (typeof SESSIONS)[number]) => string) =>
    STATUSES.map((_, at) => text(SESSIONS[at % SESSIONS.length]));
  expect(await cells("name")).toEqual(each(({ name }) => name ?? ""));
  expect(await cells("title")).toEqual(each(({ title }) => title ?? "bash"));
  expect(await cells("machine")).toEqual(each(({ machine }) => machine ?? ""));
});

/** How a row looks that tells it from the rest. */
function look(page: Page, selector: string, title: string): Promise<string[]> {
  return page.locator(selector).getByTitle(new RegExp(`^${title}\n`)).evaluate((row) => {
    const { backgroundColor, boxShadow } = getComputedStyle(row);
    return [backgroundColor, boxShadow];
  });
}

test("WUI-05: the selected and the highlighted row are told apart, and a row that moves stays itself @all", async ({ page, web }) => {
  await fed(page, web, [PREFERENCES, sessions(titled("a", "b", "c", "d")), selection("b")]);
  // The sidebar: the highlighted row is the one that has the keyboard.
  await page.keyboard.press("Control+s");
  const inSidebar = (title: string) => page.locator("#sessions").getByTitle(new RegExp(`^${title}\n`));
  await expect(inSidebar("b")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(inSidebar("c")).toBeFocused();
  const looks = async (list: string) =>
    new Set(
      (await Promise.all(["a", "b", "c"].map((title) => look(page, list, title)))).map(String),
    ).size;
  expect(await looks("#sessions")).toBe(3);
  await expect(page.locator('#sessions [aria-current="true"]')).toHaveCount(1);

  // Its news puts it first. The keyboard stays with it all the while.
  const row = await inSidebar("c").elementHandle();
  const before = (await asked(page, "report")).length;
  await tell(page, [sessions(titled("c", "d", "a", "b"))]);
  expect(await titles(page, "#sessions")).toEqual(["c", "d", "a", "b"]);
  await expect(inSidebar("c")).toBeFocused();
  expect(await inSidebar("c").evaluate((now, before) => now === before, row)).toBe(true);

  // It goes, and Enter chooses nothing until the user moves.
  await tell(page, [{ ...sessions([]), gone: ["c"] }]);
  expect(await titles(page, "#sessions")).toEqual(["d", "a", "b"]);
  await expect(page.locator("#sessions")).toBeFocused();
  // None of it was reported as the user looking at the session instead.
  const reports = (await asked(page, "report")).slice(before);
  expect(reports.filter(({ presence }) => presence === "viewed")).toEqual([]);
  await page.keyboard.press("Enter");
  expect(await asked(page, "session_select")).toEqual([]);
  await tell(page, [sessions(titled("c"))]);
  await expect(page.locator("#sessions")).toBeFocused();
  for (const [key, title] of [
    ["ArrowUp", "c"],
    ["End", "b"],
    ["ArrowDown", "b"],
    ["PageUp", "c"],
    ["PageDown", "b"],
    ["Home", "c"],
  ]) {
    await page.keyboard.press(key);
    await expect(inSidebar(title), key).toBeFocused();
  }

  // The same in the large list, whose keyboard is in the search.
  await page.keyboard.press("/");
  const search = page.getByRole("combobox", { name: "Search sessions" });
  await expect(search).toBeFocused();
  await expect(search).toHaveValue("");
  await expect(page.locator(HIGHLIGHTED)).toHaveAttribute("title", /^b\n/);
  await page.keyboard.press("ArrowUp");
  await expect(page.locator(HIGHLIGHTED)).toHaveAttribute("title", /^a\n/);
  await expect(search).toHaveAttribute("aria-activedescendant", "row-a");
  await page.mouse.move(600, 700);
  expect(await look(page, "#list-rows", "a")).not.toEqual(await look(page, "#list-rows", "b"));
  expect(await look(page, "#list-rows", "a")).not.toEqual(await look(page, "#list-rows", "c"));
  await tell(page, [sessions(titled("d", "b", "c", "a"))]);
  await expect(page.locator(HIGHLIGHTED)).toHaveAttribute("title", /^a\n/);
  await tell(page, [{ ...sessions([]), gone: ["a"] }]);
  await expect(page.locator(HIGHLIGHTED)).toHaveCount(0);
  await expect(page.locator("#annotations")).toBeHidden();
  await page.keyboard.press("Enter");
  await expect(search).toBeFocused();
  expect(await asked(page, "session_select")).toEqual([]);
  await page.keyboard.press("ArrowDown");
  await expect(page.locator(HIGHLIGHTED)).toHaveAttribute("title", /^d\n/);
  // Tab reaches a row as well, and highlights it.
  await page.locator("#list-rows").getByTitle(/^c\n/).focus();
  await expect(page.locator(HIGHLIGHTED)).toHaveAttribute("title", /^c\n/);
  await page.keyboard.press("Enter");
  expect(await asked(page, "session_select")).toMatchObject([{ session: "c" }]);
  await expect(page.getByRole("dialog", { name: "Sessions" })).toBeHidden();
});

test("WUI-05: a click on a row chooses its session, though the rows move while the button is down @all", async ({ page, web, clocks }) => {
  await fed(page, web, [PREFERENCES, sessions(titled("a", "b", "c")), selection("a")]);
  // The load screen lies over the page until it has faded.
  await expect(page.locator("#load-screen")).toBeHidden();
  const chosen: object[] = [];
  const presses = async (list: string, title: string, meanwhile: string[], up: () => Promise<void> = () => page.mouse.up()) => {
    const before = await titles(page, list);
    await page.locator(list).getByTitle(new RegExp(`^${title}\n`)).hover();
    await page.mouse.down();
    await tell(page, [{ ...sessions(titled(...meanwhile)), gone: before.filter((title) => !meanwhile.includes(title)) }]);
    // Nothing moves under the pointer.
    expect(await titles(page, list)).toEqual(before);
    await up();
  };
  for (const [title, meanwhile] of [["b", ["b", "a", "c"]], ["c", ["d", "c", "b", "a"]], ["a", ["b", "a"]]] as const) {
    await presses("#sessions", title, [...meanwhile]);
    chosen.push({ session: title });
    expect(await asked(page, "session_select")).toMatchObject(chosen);
    expect(await titles(page, "#sessions")).toEqual(meanwhile);
  }

  // Let go elsewhere, it chooses nothing, and the rows move a moment later.
  await presses("#sessions", "a", ["a", "b"], async () => {
    await page.mouse.move(700, 400);
    await page.mouse.up();
  });
  await clocks.advance(1_000);
  expect(await titles(page, "#sessions")).toEqual(["a", "b"]);
  expect(await asked(page, "session_select")).toMatchObject(chosen);

  // The large list closes on a choice, so its rows are seen as it opens again.
  await page.keyboard.press("Control+g");
  await presses("#list-rows", "b", ["b", "a"]);
  chosen.push({ session: "b" });
  expect(await asked(page, "session_select")).toMatchObject(chosen);
  await page.keyboard.press("Control+g");
  expect(await titles(page, "#list-rows")).toEqual(["b", "a"]);
});

/** The case file that the monitor library generates, which its own search and the TUI's are tested against. */
const CASES: {
  rows: { status: string; machine: string | null; name: string | null; label: string }[];
  search: { query: string; matches: number[] }[];
  pasted: { pasted: string; limit: number; query: string }[];
} = JSON.parse(
  // The tests run in the folder above this one.
  readFileSync("../../climon2-monitor/key-and-search-cases.json", "utf8"),
);

test("WUI-06: the search finds what the monitor library finds, and never reorders @all", async ({ page, web }) => {
  const rows = CASES.rows.map(({ label, status, machine, name }, order) =>
    row(`${order}`, { status, machine, name, title: label, order }),
  );
  await fed(page, web, [PREFERENCES, sessions(rows)]);
  await page.getByRole("button", { name: "Sessions list" }).click();
  const search = page.getByRole("combobox", { name: "Search sessions" });
  await expect(search).toBeFocused();
  // Playwright empties a field with the Delete key, which in an empty one asks to delete the highlighted session.
  const searches = async (text: string) => {
    if ((await search.inputValue()) !== text) {
      await search.fill(text);
    }
  };
  const found = () =>
    page.locator("#list-rows li button").evaluateAll((rows) =>
      rows.map((row) => Number(row.getAttribute("data-session"))),
    );
  for (const { query, matches } of CASES.search) {
    await searches(query);
    expect(await found(), JSON.stringify(query)).toEqual(matches);
    const said = matches.length > 0 ? "" : "No session matches";
    await expect(page.locator("#search-said")).toHaveText(said);
  }

  // A paste is one line of text, whatever is in it: it runs nothing.
  const pasted = CASES.pasted.filter(({ limit }) => limit === 4096);
  expect(pasted.length).toBeGreaterThan(0);
  for (const { pasted: text, query } of [...pasted, { pasted: "\u001b\r\u0007vim\n", query: " vim " }]) {
    await searches("");
    await pastes(page, text);
    await expect(search).toHaveValue(query);
  }
  await expect(page.locator("#list-rows li")).not.toHaveCount(0);
  // An Enter that an input method took is the input method's.
  await searches("");
  await does(page, [{ compose: ["vi", "vim"] }, { key: "Enter", code: 229 }]);
  await expect(search).toHaveValue("vim");
  await expect(page.getByRole("dialog", { name: "Sessions" })).toBeVisible();
  // One that is too long changes nothing, and the page says so.
  await searches("vim");
  await pastes(page, "x".repeat(4094));
  await expect(search).toHaveValue("vim");
  await expect(page.locator("#search-said")).toHaveText("Search is limited to 4096 bytes");
  expect(await found()).toEqual([0]);
  expect(await asked(page, "session_select")).toEqual([]);

  // The next time it is open it starts with no search.
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+g");
  await expect(search).toHaveValue("");
  expect(await found()).toEqual(rows.map((_, at) => at));
});

test("WUI-06: a session is searched for and switched to by the keyboard alone @all", async ({ page, web, clocks, used }) => {
  const other = await Program.start(web, "Other", used);
  await other.writes("other");
  const program = await shown(page, web, clocks, used);
  await page.keyboard.press("Control+g");
  await page.keyboard.type("othr");
  await expect(page.locator(HIGHLIGHTED)).toHaveAttribute("title", /^Other\n/);
  await expect(page.locator("#list-rows li")).toHaveCount(1);
  await page.keyboard.press("Enter");
  await shows(page, clocks, "other");
  // Neither the search nor the Enter reached a session.
  await page.keyboard.type("a");
  await other.gets("a");
  // From the sidebar, and back to the session it was opened over.
  await page.keyboard.press("Control+s");
  await page.keyboard.press("/");
  await page.keyboard.type("fixture");
  await page.keyboard.press("Enter");
  await shows(page, clocks, "ready");
  await page.keyboard.type("b");
  await program.gets("b");
});
