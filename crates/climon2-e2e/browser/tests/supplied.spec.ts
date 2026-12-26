// WTERM-03 at the Page layer (#1410), evidence for the threat model's
// THR-07: a session, a relay, a machine, another browser, a daemon and the
// web monitor's own words are given text that looks like markup, script, a
// style and an address, with characters that change the direction of
// writing, and it is shown in every place where the page shows such text.
// Every expectation is written from that row.
//
// The places are the page's own list, `PLACES` of the page's supplied.ts:
// the page's unit tests hold every statement of the page that writes text
// to be one of them, or the page's own words (tests/supplied.test.ts there).
// Here each part of the page is brought to show its places, and the last
// test holds the parts below to name every place of that list.
//
// What the page made of a text is read from the browser (supplied.ts): no
// text is outside a place, none became an element, a link or a script that
// ran, none can change the order of text beside it, and where the layout
// cuts one it ends with an ellipsis. What a session draws in its own rows is
// xterm.js's, and has WTERM-01 and WTERM-02. The title of a notification is
// drawn by the device, and has WPUSH-09.
import type { Page } from "@playwright/test";
import { PLACES, type Place } from "../../../climon2-web/page/src/supplied";
import { box, opensCopy, snaps } from "../copying";
import { shows } from "../drawn";
import { PREFERENCES, SETUP, asked, fed, relay, row, sessions, tell } from "../fed";
import { given } from "../given";
import { type Clocks, expect, test } from "../harness";
import { cards, dialog, settings, starts } from "../paired";
import { another, checkNumber, enterCode, pair } from "../pairing";
import { freezes, picture } from "../snapshot-mode";
import { MARK, brief, held, hostile } from "../supplied";
import type { WebMonitor } from "../web-monitor";

const WIDE = { width: 1280, height: 800 };
const PHONE = { width: 390, height: 844 };

/** The key of the relay, and the session that comes from it. */
const KEY = "ab".repeat(32);
const REMOTE = `${KEY}/2`;

const STATUS = hostile("status");
const ROWS = [
  row("1", { name: hostile("name"), title: hostile("title"), note: hostile("note"), status: STATUS, command: hostile("command"), order: 1 }),
  row(REMOTE, {
    machine: hostile("machine"),
    title: hostile("remote-title"),
    status: STATUS,
    command: hostile("remote-command"),
    delete_label: hostile("does"),
    delete_error: hostile("not-deleted"),
    annotate: hostile("barred"),
    order: 2,
  }),
  row("3", { command: hostile("only-command"), status: STATUS, order: 3 }),
];
const RELAY = relay(KEY, hostile("relay"), {
  down: true,
  state: "link_lost",
  label: hostile("link"),
  version: hostile("version"),
  address: hostile("address"),
  last_linked: hostile("linked"),
  fingerprint: hostile("fingerprint"),
  paired: hostile("paired"),
  reason: hostile("reason"),
});
const BROWSER = { id: hostile("browser-id"), name: brief("browser"), address: hostile("address-of-browser"), paired: 1_893_456_000, last_used: 1_893_456_000, views: 1, since: 1_893_456_000 };
const OTHER = { ...BROWSER, id: "77aa01bc", name: brief("other-browser"), address: hostile("paired-at"), views: 0, since: null };
const NOTIFIED = { notifications: false, notifications_working: false, notifications_ended: false, hide_names: false };
const PASSKEY = { id: "5a0f34de", name: brief("passkey"), added: 1_890_000_000, last_used: null };

const selection = (session: string | null, view = "live", message: string | null = null) => ({
  type: "selection",
  session,
  view,
  control: view === "live" ? "controlling" : null,
  message,
  older_omitted: false,
});
const monitor = (discovery_error: string | null = null) => ({ type: "monitor", starting: null, discovery_error, attention: 2 });

/** What a web monitor tells a page whose every text is hostile. */
const TOLD = [
  // Before the preferences, with which the web view begins.
  { ...SETUP, browser: hostile("browser-id"), address: hostile("address-of-browser") },
  PREFERENCES,
  monitor(),
  { type: "relays", rows: [RELAY], notice: false },
  sessions(ROWS),
  selection(REMOTE),
  { type: "browsers", browsers: [BROWSER, OTHER].map((one) => ({ ...one, ...NOTIFIED })), passkeys: [PASSKEY] },
  { type: "availability", commands: [{ id: "session.delete", reason: hostile("unable") }] },
];

/** Has `page` show the remote session among three, with everything it was told hostile. */
async function stands(page: Page, web: WebMonitor, size = WIDE): Promise<void> {
  await page.setViewportSize(size);
  await fed(page, web, TOLD);
  await expect(page.locator("#load-screen")).toBeHidden();
}

/** The answer to the latest request `type` of `page`. */
async function answers(page: Page, type: string, rest: object): Promise<void> {
  const id = (await asked(page, type)).at(-1)?.id;
  await tell(page, [{ type: "result", id, error: null, ...rest }]);
}

/** A part of the page, the places that it shows, and how a test brings it there. */
type Part = {
  name: string;
  places: Place[];
  /** The places of it that are drawn cell by cell, and those that only a screen reader says. */
  cells?: Place[];
  heard?: Place[];
  /** `looks` reads the page as it is then: nothing is wrong, and the places it shows count as shown. */
  show(page: Page, web: WebMonitor, looks: () => Promise<void>, clocks: Clocks): Promise<void>;
};

const PARTS: Part[] = [
  {
    name: "the sessions list, the header, the links slot and the annotations drawer",
    places: ["sessions-row", "sessions-row-said", "status-item", "status-machine", "links-slot", "links-slot-said", "annotations", "annotations-field"],
    async show(page, web, looks) {
      await stands(page, web);
      await tell(page, [selection("1")]);
      await page.getByRole("textbox", { name: "Terminal input" }).focus();
      await page.keyboard.press("Control+e");
      await expect(page.locator("#annotations-name")).toHaveValue(hostile("name"));
      await expect(page.locator("#annotations-note")).toHaveValue(hostile("note"));
      // A save that a daemon refuses is said in that daemon's words.
      await page.locator("#annotations-name").fill("another");
      await page.keyboard.press("Tab");
      await expect.poll(async () => (await asked(page, "annotations_set")).length).toBe(1);
      const id = (await asked(page, "annotations_set")).at(-1)?.id;
      await tell(page, [{ type: "result", id, error: { code: "unavailable", text: hostile("not-saved") } }]);
      await expect(page.locator("#annotations-says")).toContainText(MARK);
      await tell(page, [selection(REMOTE)]);
      await expect(page.locator("#header-items .machine")).toHaveText(hostile("machine"));
    },
  },
  {
    name: "the strip and the sessions sheet of a phone",
    places: ["sessions-row", "sessions-row-said", "status-item"],
    async show(page, web, looks) {
      await stands(page, web, PHONE);
      await tell(page, [selection("1")]);
      await expect(page.locator("#strip-items")).toContainText(`${MARK}:name`);
      await page.locator("#strip-sessions").click();
      await expect(page.locator("#list-rows")).toContainText(MARK);
    },
  },
  {
    name: "the large list of sessions, with the annotations of the highlighted one",
    places: ["sessions-row", "annotated"],
    async show(page, web, looks) {
      await stands(page, web);
      await tell(page, [selection("1")]);
      await page.locator("#open-list").click();
      await expect(page.locator("#list-rows")).toContainText(MARK);
      await expect(page.locator("#annotated-name")).toHaveText(hostile("name"));
      await expect(page.locator("#annotated-note")).toHaveText(hostile("note"));
    },
  },
  {
    name: "a toast, with its machine and its detail, and one that begins with its session's name",
    places: ["toast", "toast-heard"],
    heard: ["toast-heard"],
    async show(page, web, looks) {
      await stands(page, web);
      const about = { kind: "attention", state: null, session: "1", remaining_ms: 3000 };
      await tell(page, [{ type: "toast", toast: { id: 1, ...about, machine: hostile("toast-machine"), text: `${hostile("name")} • ${hostile("title")}`, detail: hostile("detail") } }]);
      await expect(page.locator("#toast-name")).toHaveText(hostile("name"));
      await expect(page.locator("#toast-rest")).toHaveText(hostile("title"));
      await looks();
      await tell(page, [{ type: "toast", toast: { id: 2, ...about, kind: "unconfirmed", machine: null, text: hostile("toast"), detail: null } }]);
      await expect(page.locator("#toast-rest")).toHaveText(hostile("toast"));
    },
  },
  {
    name: "what a screen reader hears of the session that comes to be shown: its name and title, and its machine",
    places: ["announced"],
    async show(page, web, looks) {
      await stands(page, web);
      const last = page.locator("#announced > :last-child");
      await expect(last).toHaveText(`${hostile("remote-title")}\n${hostile("machine")}`);
      await looks();
      await tell(page, [selection("1")]);
      await expect(last).toHaveText(`${hostile("name")} • ${hostile("title")}`);
    },
  },
  {
    name: "the line over the session that says what the web monitor told this web view",
    places: ["said"],
    async show(page, web, looks) {
      await stands(page, web);
      await tell(page, [{ type: "notice", text: hostile("notice") }]);
      await expect(page.locator("#said")).toHaveText(hostile("notice"));
    },
  },
  {
    name: "what stands in the place of a session: why it has no content, the take control screen, that it is too large, and the banner of a history",
    places: ["in-place"],
    async show(page, web, looks) {
      await stands(page, web);
      for (const [view, part] of [
        ["empty", "#vacant-says"],
        ["placeholder", "#take-control-says"],
        ["too_large", "#too-large-says"],
      ]) {
        await tell(page, [selection("1", view, hostile(view))]);
        await expect(page.locator(part)).toContainText(hostile(view));
        await looks();
      }
      await tell(page, [selection(null, "none"), monitor(hostile("discovery"))]);
      await expect(page.locator("#vacant-says")).toContainText(`${MARK}:discovery`);
      await looks();
      await tell(page, [selection("1", "history", hostile("history"))]);
      await expect(page.locator("#terminal")).toContainText(hostile("history"));
    },
  },
  {
    name: "the confirmation of a Delete",
    places: ["delete"],
    async show(page, web, looks) {
      await stands(page, web);
      await page.locator(`#sessions button[data-session="${REMOTE}"]`).focus();
      await page.keyboard.press("Delete");
      await expect(page.locator("#delete-panel")).toBeVisible();
      await expect(page.locator("#delete-confirm")).toHaveText(hostile("does"));
    },
  },
  {
    name: "the links dialog: a relay, its details, what a relay answered, the form that edits it and the question before it is forgotten",
    places: ["links-row", "links-detail", "links-said", "links-field", "forget"],
    async show(page, web, looks) {
      await stands(page, web);
      await page.locator("#links").click();
      await expect(page.locator("#links-panel")).toBeVisible();
      await expect(page.locator("#links-reason")).toHaveText(hostile("reason"));
      // A relay command that the relay refuses is said in its words.
      await page.locator("#links-disconnect").click();
      const id = (await asked(page, "relay_disconnect")).at(-1)?.id;
      await tell(page, [{ type: "result", id, error: { code: "unavailable", text: hostile("refused") } }]);
      await expect(page.locator("#links-said")).toHaveText(hostile("refused"));
      await looks();
      await page.locator("#links-forget").click();
      await expect(page.locator("#forget-name")).toHaveText(hostile("relay"));
      await looks();
      await page.locator("#forget-cancel").click();
      await page.locator("#links-edit").click();
      await expect(page.locator("#links-name")).toHaveValue(hostile("relay"));
      await expect(page.locator("#links-address")).toHaveValue(hostile("address"));
      await looks();
      // A pairing that the relay answers names it, and the form says so in a sentence of the page's.
      await page.locator("#links-cancel").click();
      await page.locator("#links-pair").click();
      await page.locator("#links-address").fill("yak.lan:7222");
      await page.locator("#links-pin").fill("1234-5678");
      await page.locator("#links-submit").click();
      await expect.poll(async () => (await asked(page, "relay_pair")).length).toBe(1);
      const paired = relay("cd".repeat(32), hostile("new-relay"), { fingerprint: hostile("new-fingerprint") });
      await tell(page, [{ type: "relays", rows: [RELAY, paired], notice: false }]);
      await answers(page, "relay_pair", { relay: "cd".repeat(32), name: hostile("new-relay"), suggested: hostile("suggested"), fingerprint: hostile("new-fingerprint"), known: false });
      await expect(page.locator("#links-name")).toHaveValue(hostile("suggested"));
      await expect(page.locator("#links-form-says")).toContainText(`${MARK}:suggested`);
    },
  },
  {
    name: "Settings: this browser, the paired browsers and a new name for one",
    places: ["settings", "browser-own", "browser-card", "browser-field"],
    async show(page, web, looks) {
      await stands(page, web);
      await settings(page, "This browser");
      await expect(page.locator("#browser-name")).toHaveText(brief("browser"));
      await expect(page.locator("#browser-id")).toHaveText(hostile("browser-id"));
      await looks();
      await page.getByRole("tab", { name: "Paired browsers", exact: true }).click();
      const card = cards(page, brief("other-browser"));
      await card.locator(".card").click();
      await card.getByRole("button", { name: "Rename" }).click();
      await expect(card.getByRole("textbox", { name: "New name" })).toHaveValue(brief("other-browser"));
    },
  },
  {
    name: "Settings: a passkey",
    places: ["passkey", "passkey-said"],
    async show(page, web, looks) {
      await stands(page, web);
      await settings(page, "Passkeys");
      await expect(page.locator("#passkeys .name")).toHaveText(brief("passkey"));
    },
  },
  {
    name: "the pairing of another browser: the address its code is typed at, and the browser that typed it",
    places: ["pair", "pair-field", "pair-said"],
    heard: ["pair-said"],
    async show(page, web, looks) {
      await stands(page, web);
      await tell(page, [{ type: "pairing", pairing: { state: "code", address: hostile("pair-at"), code: "7KQ2MZ4T", expires_ms: 120_000 } }]);
      await expect(dialog(page).locator("#pair-address")).toHaveText(hostile("pair-at"));
      await looks();
      await tell(page, [{ type: "pairing", pairing: { state: "check", address: hostile("pair-from"), check_number: "249807", suggested_name: brief("suggests") } }]);
      await expect(dialog(page).locator("#pair-from")).toHaveText(hostile("pair-from"));
      await expect(page.locator("#pair-name")).toHaveValue(brief("suggests"));
    },
  },
  {
    name: "the palette: why a command cannot run",
    places: ["palette"],
    async show(page, web, looks) {
      await stands(page, web);
      await page.getByRole("textbox", { name: "Terminal input" }).focus();
      await page.keyboard.press("Control+p");
      await expect(page.locator("#palette-rows")).toContainText(hostile("unable"));
    },
  },
  {
    name: "the rows of a session for a screen reader, its text in the copy panel as lines and as cells, and the picture of Snapshot mode",
    places: ["reader-row", "copy-text", "copy-cell", "picture"],
    cells: ["reader-row", "copy-text", "copy-cell", "picture"],
    async show(page, web, looks, clocks) {
      await page.setViewportSize(WIDE);
      await given(page, web, hostile("output"));
      await shows(page, clocks, `${MARK}:output`);
      await tell(page, [{ ...PREFERENCES, screen_reader_mode: true }, { type: "relays", rows: [RELAY], notice: false }, sessions(ROWS)]);
      await expect(page.locator("#reader-rows")).toContainText(MARK);
      await looks();
      await opensCopy(page);
      await snaps(page, [hostile("copied"), "and more"]);
      await expect(page.locator("#copy-text")).toHaveValue(new RegExp(MARK));
      await looks();
      await box(page, "Rectangle selection").check();
      await expect(page.locator("#copy-rows")).toContainText(MARK);
      await looks();
      await page.keyboard.press("Escape");
      await page.getByRole("textbox", { name: "Terminal input" }).focus();
      await freezes(page);
      await expect(picture(page)).toContainText(MARK);
    },
  },
];

for (const part of PARTS) {
  test(`WTERM-03: hostile text is shown as its characters in ${part.name} @all`, async ({ page, web, clocks, used }) => {
    used.sessionText(MARK);
    let asked = 0;
    page.on("dialog", () => (asked += 1));
    const address = web.address;
    const seen = new Set<Place>();
    const looks = async () => {
      // Each part that shows a session has it announced, which only a screen reader says.
      const made = await held(page, part.cells, ["announced", ...(part.heard ?? [])]);
      expect(made.faults).toEqual([]);
      made.seen.forEach((place) => seen.add(place));
    };
    await part.show(page, web, looks, clocks);
    await looks();
    expect([...seen]).toEqual(expect.arrayContaining(part.places));
    // Nothing of it ran, asked anything or took the page elsewhere.
    expect(asked).toBe(0);
    expect(new URL(page.url()).origin).toBe(new URL(address).origin);
  });
}

test("WTERM-03: the browser that waits for its approval names the one that started its pairing as text @all", async ({ page, browser, web, clocks, used }) => {
  await pair(page, web, clocks, used);
  const name = brief("starter");
  await settings(page, "This browser");
  const pane = page.getByRole("tabpanel", { name: "This browser" });
  await pane.getByRole("button", { name: "Rename" }).click();
  await pane.getByRole("textbox", { name: "New name" }).fill(name);
  await page.keyboard.press("Enter");
  await expect(page.locator("#browser-name")).toHaveText(name);
  expect((await held(page)).faults).toEqual([]);

  const fresh = await another(browser, clocks);
  await fresh.goto(web.address);
  await page.getByRole("tab", { name: "Paired browsers", exact: true }).click();
  const code = await starts(page, used);
  await enterCode(fresh, code);
  // In a sentence of the page's own, the name has no character that changes the direction of writing.
  await checkNumber(fresh, name.replace("\u202e", ""));
  const made = await held(fresh);
  expect(made.faults).toEqual([]);
  expect(made.seen).toEqual(["pairing-page"]);
  await fresh.context().close();
});

test("WTERM-03: the parts above show every place of the page's own list", () => {
  const shown = new Set([...PARTS.flatMap(({ places }) => places), "pairing-page"]);
  expect([...shown].sort()).toEqual([...PLACES].sort());
});
