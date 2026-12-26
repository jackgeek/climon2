// WLINK-01 and WLINK-02 at the Page layer (#1408): where a web view draws
// the machine of a relay's session, what its links slot shows, and what it
// shows of a relay whose link is down. Every expectation is written from
// those two rows, from resolutions #1135 and #1139 (items 18, 20, 26 and 27),
// from the owner's decision 7 on #1455 and from the web view protocol's
// `relays`, `sessions` and `toast`.
//
// The test feeds the page what a web monitor would tell it, so that relays
// and their sessions are there with the names the test chooses, and a link
// goes down at a moment that the test knows. That a web monitor tells this of
// real relays, and raises the toast when a real link goes down, is held at
// the Web layer (`tests/web_links.rs`). What is a chip is read from the
// browser: where the text is, and how it is drawn.
import type { Locator, Page } from "@playwright/test";
import { PREFERENCES, fed, relay, row, sessions, tell } from "../fed";
import { given } from "../given";
import { expect, test } from "../harness";
import { CONFIRMATION } from "../panels";
import { lettered, widensText } from "../wider-text";

const WIDE = { width: 1280, height: 800 };
const PHONE = { width: 390, height: 844 };

const [YAK, LAPTOP, LOCAL] = ["aa".repeat(32), "bb".repeat(32), "cc".repeat(32)];

/** The ground of a chip, and the colours of a mark whose link is down and of the label `Link lost`. */
const CHIP = "rgb(213, 216, 223)";
const DOWN = "rgb(224, 108, 117)";
const LINK_LOST = "rgb(213, 139, 145)";

function relays(down: string[] = [], notice = false): object {
  // A relay may be called as this machine is.
  const rows = [
    [YAK, "yak"],
    [LAPTOP, "laptop"],
    [LOCAL, "local"],
  ];
  return { type: "relays", rows: rows.map(([key, name]) => relay(key, name, { down: down.includes(name) })), notice };
}

/** A session of this machine whose name and title are written to look like a machine's, and one of each relay. */
const MINE = "1";
const ROWS = [
  row(MINE, { name: "laptop: api", title: "yak", order: 1 }),
  row(`${YAK}/2`, { name: "web", title: "npm run dev", machine: "yak", order: 2 }),
  row(`${LAPTOP}/3`, { title: "cargo build", machine: "laptop", order: 3 }),
  row(`${LOCAL}/4`, { name: "db", title: "psql", machine: "local", order: 4 }),
];
const SESSIONS = [MINE, `${YAK}/2`, `${LAPTOP}/3`, `${LOCAL}/4`];
/** The machine of each, as the web monitor remembers it. */
const MACHINES = [null, "yak", "laptop", "local"];
/** What each is called in full. */
const LABELS = ["laptop: api • yak", "web • npm run dev", "cargo build", "db • psql"];

function selection(session: string | null, rest: object = {}): object {
  const live = { view: "live", control: "controlling", message: null, older_omitted: false };
  return { type: "selection", session, ...live, ...rest };
}

/** How `one` is drawn: its ground and its colour, and whether it is struck through as a mark is. */
function drawn(one: Locator): Promise<{ ground: string; colour: string; struck: boolean }> {
  return one.evaluate((one) => {
    const { backgroundColor, color } = getComputedStyle(one);
    const stroke = getComputedStyle(one, "::after");
    const seen = stroke.content !== "none" && stroke.backgroundColor === color && Number.parseFloat(stroke.height) >= 2;
    return { ground: backgroundColor, colour: color, struck: seen };
  });
}

/** Whether `one` is a chip: text on the ground that only a machine has. */
async function isChip(one: Locator): Promise<boolean> {
  return (await drawn(one)).ground === CHIP;
}

/** The elements of `page` that are drawn as a chip and can be seen, by their text. */
function chips(page: Page): Promise<string[]> {
  return page.evaluate((chip) => {
    const all = [...document.querySelectorAll("#view *")] as HTMLElement[];
    const seen = all.filter((one) => getComputedStyle(one).backgroundColor === chip && one.checkVisibility({ visibilityProperty: true }));
    return seen.map((one) => one.textContent ?? "");
  }, CHIP);
}

/** The marks of the links slot: which is filled, and which has its link down. */
function marks(page: Page): Promise<{ source: boolean; down: boolean }[]> {
  return page.locator("#links .mark").evaluateAll((marks) =>
    marks.map((mark) => {
      const { backgroundColor, color } = getComputedStyle(mark);
      return { source: backgroundColor === color, down: (mark as HTMLElement).dataset.down === "true" };
    }),
  );
}

/** The one name that the links slot shows, and whether it is a chip. */
async function named(page: Page): Promise<{ name: string; chip: boolean } | null> {
  const seen = page.locator("#links-names > *").filter({ visible: true });
  if ((await seen.count()) === 0) {
    return null;
  }
  await expect(seen).toHaveCount(1);
  return { name: (await seen.textContent()) ?? "", chip: await isChip(seen) };
}

test("WLINK-01: a relay's session has its machine as a chip apart from its text, a local one has none, and the links slot names where the selected session comes from", async ({ page, web }, info) => {
  await page.setViewportSize(WIDE);
  await fed(page, web, [PREFERENCES, relays(), sessions(ROWS), selection(MINE)]);
  await expect(page.locator("#load-screen")).toBeHidden();

  // The sidebar: the machine is plain text in a place of its own, and a local session's place is empty.
  const sidebar = page.locator("#sessions li button");
  await expect(sidebar).toHaveCount(4);
  for (const [at, machine] of MACHINES.entries()) {
    const cell = sidebar.nth(at).locator(".machine");
    await expect(cell).toHaveText(machine ?? "");
    expect(await isChip(cell)).toBe(false);
    // What the session says is in its own places, and none of it is in the machine's.
    await expect(sidebar.nth(at).locator(".name")).toHaveText(ROWS[at] === ROWS[2] ? "cargo build" : LABELS[at].split(" • ")[0]);
  }

  // The header: a chip before the label of a relay's session and none before a local one's, and the slot.
  const slot = page.locator("#links");
  const expected = [
    { filled: 0, name: "local", chip: false, says: "Selected session comes from this machine." },
    { filled: 1, name: "yak", chip: true, says: "Selected session comes from the relay yak." },
    { filled: 2, name: "laptop", chip: true, says: "Selected session comes from the relay laptop." },
    // The relay that is called `local` is a relay: its mark is not this machine's, and its name is a chip.
    { filled: 3, name: "local", chip: true, says: "Selected session comes from the relay local." },
  ];
  const widths: number[] = [];
  for (const [at, session] of SESSIONS.entries()) {
    await tell(page, [selection(session)]);
    await expect(page.locator("#label .label")).toHaveText(LABELS[at]);
    const chip = page.locator("#label .machine");
    if (MACHINES[at] === null) {
      await expect(chip).toBeHidden();
    } else {
      await expect(chip).toHaveText(MACHINES[at]);
      expect(await isChip(chip)).toBe(true);
    }
    const { filled, name, chip: isRelay, says } = expected[at];
    expect((await marks(page)).map(({ source }) => source)).toEqual([0, 1, 2, 3].map((mark) => mark === filled));
    expect(await named(page)).toEqual({ name, chip: isRelay });
    await expect(slot).toHaveAttribute("aria-label", says);
    await expect(page.getByRole("img", { name: says })).toBeVisible();
    // Every chip that is in sight is a machine that the web monitor named, and no text of a session is one.
    const machine = MACHINES[at];
    expect(await chips(page)).toEqual(machine === null ? [] : [machine, machine]);
    widths.push(((await slot.boundingBox()) as { width: number }).width);
    if (at === 1) {
      await page.screenshot({ path: info.outputPath("wide-remote-session.png") });
    }
  }
  // The slot is as wide for one session as for another: choosing one never folds the header.
  expect(new Set(widths).size).toBe(1);
  // With no session selected no mark is filled, and no name follows.
  await tell(page, [selection(null, { view: "none", control: null })]);
  expect((await marks(page)).map(({ source }) => source)).toEqual([false, false, false, false]);
  expect(await named(page)).toBeNull();
  await expect(slot).toHaveAttribute("aria-label", "No session selected.");

  // The large list: a chip in the machine's column, and a blank cell for a local session.
  await tell(page, [selection(MINE)]);
  await page.keyboard.press("Control+g");
  const listed = page.locator("#list-rows li button");
  await expect(listed).toHaveCount(4);
  for (const [at, machine] of MACHINES.entries()) {
    const cell = listed.nth(at).locator(".machine");
    await expect(cell).toHaveText(machine ?? "");
    expect(await isChip(cell)).toBe(machine !== null);
  }
  await page.screenshot({ path: info.outputPath("wide-sessions-list.png") });
  await page.keyboard.press("Escape");

  // A toast: the chip is the machine that the web monitor names with it, and never a part of its text.
  const toast = { id: 1, kind: "attention", state: null, detail: null, remaining_ms: 3000 };
  await tell(page, [{ type: "toast", toast: { ...toast, session: SESSIONS[1], machine: "yak", text: "web • npm run dev" } }]);
  await expect(page.locator("#toast-machine")).toHaveText("yak");
  expect(await isChip(page.locator("#toast-machine"))).toBe(true);
  await tell(page, [{ type: "toast", toast: { ...toast, id: 2, session: MINE, machine: null, text: "laptop: api • yak" } }]);
  await expect(page.locator("#toast-line")).toContainText("laptop: api");
  await expect(page.locator("#toast-machine")).toBeHidden();
  await tell(page, [{ type: "toast", toast: null }]);

  // The Delete confirmation.
  for (const [at, machine] of MACHINES.entries()) {
    await page.locator(`#sessions button[data-session="${SESSIONS[at]}"]`).focus();
    await page.keyboard.press("Delete");
    const dialog = page.getByRole("dialog", { name: CONFIRMATION.name });
    await expect(dialog.locator("#delete-label")).toHaveText(LABELS[at]);
    if (machine === null) {
      await expect(dialog.locator("#delete-machine")).toBeHidden();
    } else {
      await expect(dialog.locator("#delete-machine")).toHaveText(machine);
      expect(await isChip(dialog.locator("#delete-machine"))).toBe(true);
    }
    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
  }

  // A phone: the chip is before the label on the strip, and nothing is said of links while every link is up.
  await page.setViewportSize(PHONE);
  for (const [at, session] of SESSIONS.entries()) {
    await tell(page, [selection(session)]);
    await expect(page.locator("#strip-label .label")).toHaveText(LABELS[at]);
    const chip = page.locator("#strip-label .machine");
    if (MACHINES[at] === null) {
      await expect(chip).toBeHidden();
    } else {
      await expect(chip).toHaveText(MACHINES[at]);
      expect(await isChip(chip)).toBe(true);
    }
    await expect(page.locator("#strip-links")).toBeHidden();
    if (at === 1) {
      await page.screenshot({ path: info.outputPath("phone-remote-session.png") });
    }
  }
});

test("WLINK-01: a long machine name is cut by the layout and the session's own text stays in sight", async ({ page, web }, info) => {
  const long = "a-machine-with-a-very-long-name-that-goes-on-and-on-past-every-edge";
  const rows = [row(`${YAK}/2`, { name: "web", title: "npm run dev", machine: long })];
  const told = { type: "relays", rows: [relay(YAK, long)], notice: false };
  for (const [layout, size, label] of [
    ["wide", WIDE, "#label"],
    ["phone", PHONE, "#strip-label"],
  ] as const) {
    await page.setViewportSize(size);
    await fed(page, web, [PREFERENCES, told, sessions(rows), selection(`${YAK}/2`)]);
    await expect(page.locator("#load-screen")).toBeHidden();
    const chip = page.locator(`${label} .machine`);
    await expect(chip).toHaveText(long);
    const cut = await chip.evaluate((one) => one.scrollWidth > one.clientWidth && getComputedStyle(one).textOverflow === "ellipsis");
    expect(cut).toBe(true);
    const name = (await page.locator(`${label} .label`).boundingBox()) as { width: number };
    expect(name.width).toBeGreaterThanOrEqual(22);
    // Nothing is wider than the page.
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.screenshot({ path: info.outputPath(`${layout}-long-machine-name.png`) });
  }
});

test("WLINK-01: the links slot gives way to the tools where a line has no room for both, and by as much for one session as for another", async ({ page, web }) => {
  await widensText(page);
  await page.setViewportSize({ width: 800, height: 500 });
  await fed(page, web, [PREFERENCES, relays([], true), sessions(ROWS), selection(MINE)]);
  await expect(page.locator("#load-screen")).toBeHidden();
  const slots = new Set<string>();
  for (const [at, session] of SESSIONS.entries()) {
    await tell(page, [selection(session)]);
    await expect(page.locator("#label .label")).toHaveText(LABELS[at]);
    await lettered(page);
    // What it says of the links is whole: the name, which the label has too, is cut.
    const cut = await page.locator("#links-names, #links-notice").evaluateAll((all) => all.map((one) => one.scrollWidth > one.clientWidth));
    expect(cut).toEqual([true, false]);
    await expect(page.locator("#settings")).toBeInViewport({ ratio: 1 });
    slots.add(JSON.stringify([await page.locator("#links").boundingBox(), await page.locator("#header").boundingBox()]));
  }
  expect(slots.size).toBe(1);
});

for (const [layout, size] of [
  ["wide", WIDE],
  ["phone", PHONE],
] as const) {
  test(`WLINK-02: a relay whose link is down has a red mark that is not told by colour alone, its session shows its history read-only, and its toast has its chip (${layout})`, async ({ page, web }, info) => {
    await page.setViewportSize(size);
    const mine = `${LAPTOP}/3`;
    await given(page, web, "what was there");
    const up = [relays(), sessions(ROWS), selection(mine), { type: "show", restoration: 2, session: mine, columns: 60, rows: 10 }];
    await tell(page, up);
    const wide = layout === "wide";
    const [status, control] = wide ? ["#status", "#control"] : ["#strip-status", "#strip-control"];
    const mark = page.locator("#links .mark").nth(2);
    const count = page.locator("#strip-links");
    if (wide) {
      expect((await marks(page)).map(({ down }) => down)).toEqual([false, false, false, false]);
      expect((await drawn(mark)).struck).toBe(false);
    } else {
      await expect(count).toBeHidden();
    }

    // The link goes down.
    const lost = { state: "link_lost", letter: "L", status: "Link lost" };
    const banner = "Link lost · Reconnecting... · read-only history";
    await tell(page, [
      relays(["laptop"]),
      sessions([{ ...ROWS[2], ...lost }]),
      selection(mine, { view: "history", control: "history", message: banner }),
      { type: "toast", toast: { id: 1, kind: "link", state: "link_lost", session: null, machine: "laptop", text: "Link lost", detail: null, remaining_ms: 3000 } },
    ]);
    if (wide) {
      // Red, and struck through, which no mark is whose link is up; it is still the filled one.
      expect(await marks(page)).toEqual([
        { source: false, down: false },
        { source: false, down: false },
        { source: true, down: true },
        { source: false, down: false },
      ]);
      expect(await drawn(mark)).toMatchObject({ colour: DOWN, struck: true });
      expect((await drawn(page.locator("#links .mark").nth(1))).struck).toBe(false);
      const says = "Selected session comes from the relay laptop. Link down: laptop.";
      await expect(page.getByRole("img", { name: says })).toBeVisible();
      // Its row shows the link's state.
      const row = page.locator(`#sessions button[data-session="${mine}"]`);
      await expect(row.locator(".status")).toHaveText("Link lost");
    } else {
      // One mark with the count of relays that are down, in red, which says what it stands for.
      await expect(count).toHaveText("○ 1");
      expect((await drawn(count.locator(".links"))).colour).toBe(DOWN);
      await expect(page.getByRole("img", { name: "1 relay link down" })).toBeVisible();
    }
    await expect(page.locator(status)).toHaveText("Link lost");
    await expect(page.locator("#banner")).toHaveText(banner);
    await expect(page.locator(control)).toHaveText("Read-only");
    // The link toast: the relay's chip, and the colour of the label that its rows now show.
    await expect(page.locator("#toast-machine")).toHaveText("laptop");
    expect(await isChip(page.locator("#toast-machine"))).toBe(true);
    await expect(page.locator("#toast-rest")).toHaveText("Link lost");
    const edge = await page.locator("#toast").evaluate((toast) => getComputedStyle(toast).borderTopColor);
    expect(edge).toBe(LINK_LOST);
    expect((await drawn(page.locator(`${status} .status`))).colour).toBe(LINK_LOST);
    await expect(page.locator("#toast-status")).toHaveText("laptop Link lost");
    await page.screenshot({ path: info.outputPath(`${layout}-relay-down.png`) });

    // A second relay down, and changes not followed.
    await tell(page, [{ type: "toast", toast: null }, relays(["laptop", "yak"], true)]);
    if (wide) {
      expect((await marks(page)).map(({ down }) => down)).toEqual([false, true, true, false]);
      await expect(page.locator("#links-notice")).toHaveText("changes not followed");
    } else {
      await expect(count).toHaveText("○ 2");
      await expect(page.getByRole("img", { name: "2 relay links down. Relay changes not followed" })).toBeVisible();
    }

    // The link comes back.
    await tell(page, [relays(), sessions([ROWS[2]]), selection(mine)]);
    await expect(page.locator("#banner")).toBeHidden();
    await expect(page.locator(status)).toHaveText("Idle");
    if (wide) {
      expect((await marks(page)).map(({ down }) => down)).toEqual([false, false, false, false]);
      expect((await drawn(mark)).struck).toBe(false);
      await expect(page.locator("#links-notice")).toBeHidden();
      await expect(page.locator(control)).toHaveText("Controlling");
    } else {
      await expect(count).toBeHidden();
    }
  });
}
