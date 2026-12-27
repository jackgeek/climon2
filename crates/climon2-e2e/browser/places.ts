// Every panel and state of the page, for the tests that hold what is true of
// all of them (WACC-01, WACC-04). A walk brings the page to some of them, one
// after the other, and says each time that there is something new to look at.
//
// A ticket that adds a panel or a state adds it to a walk here. If it does
// not, `accessibility.spec.ts` fails and names it (looks.ts).
import { type Browser, type BrowserContextOptions, type Page, expect } from "@playwright/test";
import { cut } from "./attempts";
import type { Used } from "./blanket";
import { opensCopy, snaps } from "./copying";
import { BINDINGS, PREFERENCES, SETUP, asked, fed, relay, row, sessions, tell } from "./fed";
import type { Clocks } from "./harness";
import { ASK_EVERY, approve, checkNumber, enterCode, shownCode, signedIn } from "./pairing";
import { middle, onScreenKeyboard } from "./phone";
import { REST, resizeWindow } from "./room";
import type { WebMonitor } from "./web-monitor";

/** A device, as Playwright makes a context of one, and the layout that the page has on it. */
export type Device = { name: string; phone: boolean; touch: boolean; use: BrowserContextOptions };

const touch = { hasTouch: true, isMobile: true };
/** The devices on which each layout is looked at. A phone on its side and a small window have the phone layout, and a tablet the wide one. */
export const DEVICES: readonly Device[] = [
  { name: "computer", phone: false, touch: false, use: { viewport: { width: 1280, height: 800 } } },
  { name: "tablet", phone: false, touch: true, use: { viewport: { width: 1180, height: 820 }, ...touch } },
  { name: "phone", phone: true, touch: true, use: { viewport: { width: 390, height: 844 }, ...touch } },
  { name: "phone on its side", phone: true, touch: true, use: { viewport: { width: 844, height: 390 }, ...touch } },
  { name: "small window", phone: true, touch: false, use: { viewport: { width: 390, height: 760 } } },
];

/** Where a walk goes, and `look`, which it calls at each place with what a user would call that place. */
export type Visit = {
  page: Page;
  web: WebMonitor;
  clocks: Clocks;
  used: Used;
  device: Device;
  look(place: string): Promise<void>;
};

/** A page of `browser` on `device`, whose clock stands still with the others of `clocks`. */
export async function on(browser: Browser, clocks: Clocks, { use }: Device): Promise<Page> {
  const page = await (await browser.newContext(use)).newPage();
  await clocks.joins(page);
  return page;
}

const [YAK, LAPTOP, OLD] = ["aa".repeat(32), "bb".repeat(32), "cc".repeat(32)];
const ADDRESS = "http://localhost:7280";

const own = {
  id: "5f2c91ab",
  name: "Chrome, Linux",
  address: ADDRESS,
  paired: 1_890_000_000,
  last_used: 1_890_000_000,
  views: 1,
  since: 1_890_000_000,
  notifications: true,
  notifications_working: true,
  notifications_ended: false,
  hide_names: false,
};
const tablet = { ...own, id: "77aa01bc", name: "Kitchen tablet", views: 0, since: null };

/** Each status that a session can have, with its letter. */
const STATUSES = [
  ["running", "R", "Running"],
  ["needs_attention", "!", "Needs attention"],
  ["idle", "I", "Idle"],
  ["succeeded", "S", "Succeeded"],
  ["failed_exit", "F", "Failed (exit 2)"],
  ["starting", null, "Starting"],
  ["disconnected", "D", "Disconnected"],
] as const;
const ROWS = STATUSES.map(([state, letter, status], order) =>
  row(`${order + 1}`, { title: `title ${state}`, state, letter, status, order }),
);
// One with everything that a user can give it, and one of another machine whose Delete failed.
ROWS[0] = { ...ROWS[0], name: "api", colour: "red", note: "the note" };
ROWS[1] = { ...ROWS[1], machine: "desk", delete_error: "Not connected" };

export const selection = (view = "live", control: string | null = "controlling", rest: object = {}) => ({
  type: "selection",
  session: "1",
  view,
  control,
  message: null,
  older_omitted: false,
  ...rest,
});
const lost = { down: true, state: "link_lost", label: "link lost", reason: "connection refused; check that the relay runs" };
const again = { down: true, state: "pair_again", label: "pair again", version: null, reason: "the relay forgot this monitor; pair again", commands: ["pair_again", "edit", "forget"] };
const relays = (notice = false) => ({ type: "relays", rows: [relay(YAK, "yak"), relay(LAPTOP, "laptop", lost), relay(OLD, "old", again)], notice });
const monitor = (starting: object | null = null, discovery_error: string | null = null) => ({ type: "monitor", starting, discovery_error, attention: 1 });
const browsers = { type: "browsers", browsers: [own, tablet], passkeys: [{ id: "5a0f34de", name: "Garden key", added: 1_890_000_000, last_used: null }] };

/** The keys of a user who changed one, bound one that a browser keeps for itself, and has one that is not used. */
const KEYS = {
  ...BINDINGS,
  notice: "keybindings.toml could not be read: the default keys are used.",
  commands: BINDINGS.commands.map((command, at) => {
    const source = at === 0 ? "saved" : command.source;
    const warnings = at === 0 ? ["The browser keeps this key for itself."] : [];
    return { ...command, source, ignored: at === 1, keys: command.keys.map((key) => ({ ...key, source, warnings })) };
  }),
};

/** The preferences of a user who has all of the buttons in the key row, and some keys. */
const TASTE = {
  ...PREFERENCES,
  key_row: "Esc Tab Ctrl Alt Shift Enter Up Down PageUp Delete F5 web.compose web.copy web.font_smaller web.font_larger web.full_screen web.settings".split(" "),
};

/** What the web monitor tells of a user who has used all that there is. */
export const TOLD = [TASTE, KEYS, monitor(), relays(true), browsers, sessions(ROWS), selection()];

const toast = (kind: string, rest: object = {}) => ({
  type: "toast",
  toast: { id: 1, kind, session: "2", machine: "desk", state: null, text: "cargo build", detail: null, remaining_ms: 3000, ...rest },
});

/** Presses what opens a panel in the layout of the visit: `wide`, or `phone`. */
async function presses({ page, device }: Visit, wide: string, other: string): Promise<void> {
  await page.locator(device.phone ? other : wide).click();
}

/** Opens a panel by its button in the wide layout and in the key row, and in a small window, which has neither, by its command. */
async function way(visit: Visit, wide: string, key: string, command: string): Promise<void> {
  if (visit.device.touch) {
    await visit.page.locator(key).click();
  } else if (visit.device.phone) {
    await DIALOGS.list(visit);
    await tab(visit, "Commands");
    await visit.page.locator("#palette-search").fill(command);
    await visit.page.keyboard.press("Enter");
  } else {
    await visit.page.locator(wide).click();
  }
}

/** What a user does for each dialog of the page to open, by its ID, from a page that shows a session and no panel. */
export const DIALOGS: Record<string, (visit: Visit) => Promise<void>> = {
  list: (visit) => visit.page.locator(visit.device.phone ? "#strip-sessions" : visit.device.touch ? "#header-sessions" : "#open-list").click(),
  "settings-panel": (visit) => way(visit, "#settings", "#key-settings", "Settings"),
  "compose-panel": (visit) => way(visit, "#compose", "#key-compose", "Compose"),
  "copy-panel": (visit) => way(visit, "#copy", "#key-copy", "Select and copy"),
  "links-panel": (visit) => presses(visit, "#links", "#strip-links"),
  async "delete-panel"(visit) {
    await DIALOGS.list(visit);
    await visit.page.locator("#search").press("Delete");
  },
  async "rebind-panel"(visit) {
    await keys(visit);
    await visit.page.locator("#keys-reset-all").click();
  },
  async "forget-panel"(visit) {
    await DIALOGS["links-panel"](visit);
    await visit.page.locator("#links-forget").click();
  },
  "pair-panel": ({ page }) =>
    tell(page, [{ type: "pairing", pairing: { state: "code", address: ADDRESS, code: "7KQ2MZ4T", expires_ms: 120_000 } }]),
};

/** Opens the dialog `id`, and waits until it is there. */
export async function reaches(visit: Visit, id: string): Promise<void> {
  await DIALOGS[id](visit);
  await expect(visit.page.locator(`#${id}`)).toBeVisible();
}

/** Opens a panel that is a tab of the list in the phone layout. In the wide one it has a `button`, and a `key` where a key row stands in for the buttons. */
async function tabbed(visit: Visit, name: string, button: string, key: string): Promise<void> {
  const { page, device } = visit;
  if (device.phone) {
    await DIALOGS.list(visit);
    await tab(visit, name);
  } else if (device.touch) {
    await page.locator("#terminal textarea").focus();
    await page.keyboard.press(key);
  } else {
    await page.locator(button).click();
  }
  await expect(page.locator("#list")).toBeVisible();
}

const commands = (visit: Visit) => tabbed(visit, "Commands", "#commands", "Control+p");
const keys = (visit: Visit) => tabbed(visit, "Keys", "#keys", "Control+b");

/** Has `page` show a web view that is told `TOLD` and then `more`, with no panel open. Its web monitor is set up as `setup` says. */
export async function begins({ page, web, device }: Visit, more: object[] = [], setup: object = SETUP): Promise<void> {
  await fed(page, web, [setup, ...TOLD, ...more]);
  // It fades on a clock of the browser's own.
  await page.locator("#load-screen").evaluate((screen) => screen.getAnimations().forEach((fade) => fade.finish()));
  if (device.phone) {
    // A phone opens on the sessions list.
    await page.keyboard.press("Escape");
  }
  await expect(page.getByRole("dialog")).toHaveCount(0);
}

/** Goes to the tab `name` of the sheet that is open. */
async function tab({ page }: Visit, name: string): Promise<void> {
  await page.getByRole("tab", { name, exact: true }).click();
}

/** Ends the fade of the load screen, which runs on a clock of the browser's own. */
function unfaded(page: Page): Promise<void> {
  return page.locator("#load-screen").evaluate((screen) => screen.getAnimations().forEach((fade) => fade.finish()));
}

/** Opens the page of a browser that is not paired, and waits for its pairing page. */
async function unpaired(page: Page, web: WebMonitor): Promise<void> {
  await page.goto(web.address);
  await expect(page.locator("#pairing .box").first()).toBeFocused();
  await unfaded(page);
}

/** What the page shows before there is a web view, and in its place once something ended it. */
async function withoutView({ page, web, clocks, used, look }: Visit): Promise<void> {
  const script = /\/assets\/main\.[0-9a-f]+\.js$/;
  await page.route(script, (route) => route.fulfill({ status: 404 }));
  await page.goto(web.address);
  await page.locator("#load-screen").evaluate((screen) => screen.getAnimations().forEach((fade) => fade.pause()));
  await look("the load screen");
  await unfaded(page);
  await look("a page whose script did not start");
  await page.unroute(script);

  await unpaired(page, web);
  await look("the pairing page");
  // A web monitor of another build has the page reload itself once.
  await page.route("**/pair?build=*", (route) => route.fulfill({ status: 409 }));
  const reloaded = page.waitForEvent("load");
  await enterCode(page, "22222222");
  await reloaded;
  await enterCode(page, "22222222");
  await expect(page.locator("#out-of-date")).toBeVisible();
  await unfaded(page);
  await look("a page that is out of date");
  await page.unroute("**/pair?build=*");

  await unpaired(page, web);
  await enterCode(page, "22222222");
  await expect(page.locator("#pairing-said")).toHaveText(/not accepted/);
  await look("the pairing page after a wrong code");
  const terminal = web.terminal(["web", "pair"]);
  await enterCode(page, await shownCode(terminal, used));
  const number = await checkNumber(page);
  await look("the pairing page with its check number");
  await approve(terminal, number, "keys");
  await clocks.advance(ASK_EVERY);
  await signedIn(page);

  // Nothing comes from it for so long that the page tries again, and the web monitor does not answer.
  process.kill(web.pid, "SIGSTOP");
  try {
    await expect(async () => {
      await page.clock.runFor(15_000);
      expect(await page.locator("#lost-trying").isVisible()).toBe(true);
    }).toPass();
    await look("a page that tries to connect");
    await page.clock.runFor(30_000);
    await expect(page.locator("#lost-reload")).toBeVisible();
    await look("a connection that is lost for long");
  } finally {
    process.kill(web.pid, "SIGCONT");
  }
  await page.evaluate(() => dispatchEvent(new Event("online")));
  await expect(page.locator("#lost")).toBeHidden();

  // The browser keeps its key, and the web monitor knows it no more.
  const revoke = web.terminal(["web", "revoke", "Chrome, Linux"]);
  await revoke.shows("Revoked ");
  expect(await revoke.exit()).toBe(0);
  await expect(page.locator("#pairing-forget")).toBeVisible();
  await look("the pairing page of a revoked browser");

  await page.addInitScript(() => Object.defineProperty(globalThis, "isSecureContext", { get: () => sessionStorage.getItem("plain") === null }));
  await page.evaluate(() => sessionStorage.setItem("plain", ""));
  await page.goto(web.address);
  await expect(page.locator("#not-secure")).toBeVisible();
  await unfaded(page);
  await look("a page at an address that is not secure");
}

/** A page that cannot draw, and one that is of the release before and holds what its user typed. */
async function ended(visit: Visit): Promise<void> {
  const { page, look } = visit;
  await begins(visit);
  // The browser tells of an error of the page's script that nothing caught.
  await page.evaluate(() => {
    const { src } = document.querySelector("script[type=module]") as HTMLScriptElement;
    dispatchEvent(new ErrorEvent("error", { filename: src, error: new Error("the test's") }));
  });
  await expect(page.locator("#cannot-draw")).toBeVisible();
  await look("a page that cannot draw");

  await begins(visit);
  await reaches(visit, "compose-panel");
  await page.locator("#compose-text").fill("a draft");
  // The one request that this page can still make by HTTP is answered as the web monitor of another build does.
  await page.route("**/pair?build=*", (route) => route.fulfill({ status: 409 }));
  await page.evaluate(() => {
    const box = document.querySelector("#pairing .box") as HTMLInputElement;
    box.value = "22222222";
    box.dispatchEvent(new Event("input"));
    document.getElementById("pairing-enter")?.click();
  });
  await expect(page.locator("#upgraded")).toBeVisible();
  await look("a page whose web monitor was upgraded");
}

/** The web view with no panel open: each state of the session in it, and of the page. */
async function view(visit: Visit): Promise<void> {
  const { page, device, look } = visit;
  const { phone, touch } = device;
  await begins(visit);
  await look("a session that is shown");
  await tell(page, [{ ...TASTE, key_mode: "prefixed" }]);
  await page.keyboard.press("Control+5");
  await expect(page.locator(phone ? "#strip-prefix" : "#prefix")).toBeVisible();
  await look("a prefix that waits for its key");
  await page.keyboard.press("Escape");
  await tell(page, [TASTE, selection("live", "acquiring")]);
  await look("a session whose control is asked for");
  await tell(page, [selection("placeholder", "not_controlling", { message: "This session is not controlled here." })]);
  await expect(page.locator("#take-control")).toBeVisible();
  await look("a session that another monitor controls");
  await tell(page, [selection("too_large", null, { message: "This session's screen is too large to show here" })]);
  await expect(page.locator("#too-large")).toBeVisible();
  await look("a session that is too large");
  await tell(page, [selection("empty", null, { message: "Starting" })]);
  await expect(page.locator("#vacant")).toBeVisible();
  await look("a session with nothing to show");
  await tell(page, [selection("live", "controlling", { older_omitted: true }), { type: "show", restoration: 1, session: "1", columns: 60, rows: 10 }]);
  await page.evaluate(() => gives("a row\r\n".repeat(14)));
  await page.clock.runFor(200);
  await page.locator("#terminal .xterm-screen").hover();
  await expect(async () => {
    await page.mouse.wheel(0, -10_000);
    await page.clock.runFor(200);
    expect(await page.locator("#older").isVisible()).toBe(true);
  }).toPass();
  await expect(page.locator("#live")).toBeVisible();
  await look("a session that is scrolled back");
  await tell(page, [monitor(null, "the pass deadline passed"), selection("history", null, { older_omitted: true, message: "Failed (exit 2)" })]);
  await expect(page.locator("#banner")).toBeVisible();
  await look("a session's history, of which the oldest is not there");
  await tell(page, [selection()]);
  await tell(page, [{ type: "notice", text: "A notice" }]);
  await expect(page.locator("#said")).toHaveText("A notice");
  await look("a notice");
  for (const [kind, rest] of Object.entries(TOASTS)) {
    await tell(page, [toast(kind, rest)]);
    await expect(page.locator("#toast")).toBeVisible();
    await look(`a toast: ${kind}`);
  }
  // What began beside a toast goes on under it.
  const { x, y } = await middle(page, "#terminal");
  await page.mouse.move(x, y);
  await page.mouse.down();
  await expect(page.locator("#toast")).toHaveClass("passed");
  await look("a toast while the mouse is pressed beside it");
  await page.mouse.up();
  await tell(page, [{ type: "toast", toast: null }]);
  if (device.touch && !phone) {
    // A tablet whose window is that small has the phone layout.
    return;
  }
  const { width, height } = device.use.viewport as { width: number; height: number };
  if (device.touch) {
    // What Safari leaves on an iPhone on its side.
    await onScreenKeyboard(page, height - 94);
    await expect(page.locator("#strip")).toBeHidden();
    await look("an on-screen keyboard that leaves room for the key row alone");
    await onScreenKeyboard(page, 0);
    await expect(page.locator("#strip")).toBeVisible();
  }
  // Room for a row and a half, or two.
  const room = await page.locator("#terminal").evaluate((terminal) => terminal.clientHeight);
  await resizeWindow(page, width, height - room + 30);
  await page.clock.runFor(REST);
  await expect(page.locator("#vacant.small")).toBeVisible();
  await look("a window that is too small for a session");
}

/** The kinds of toast, with what each has that the others have not. */
const TOASTS: Record<string, object> = {
  attention: { session: "1", text: "api • cargo build" },
  failed: { detail: "exit 2" },
  succeeded: {},
  copy: {},
  overflow: { session: null, machine: null },
  notice: { session: null, machine: null },
  hint: { session: null, machine: null },
  announcement: { session: null, machine: null },
  link: { session: null },
  unconfirmed: {},
};

/** The parts of the wide layout that can be put away, and those of a phone that its device has. */
async function ways(visit: Visit): Promise<void> {
  const { page, device, look } = visit;
  const { phone, touch } = device;
  const every = ["label", "status", "control", "key_mode", "error", "links", "palette_hint"].map((item) => ({ item }));
  await begins(visit, [], { ...SETUP, header_items: every, strip_items: [...every].reverse() });
  await expect(page.locator(phone ? "#strip-items .palette_hint" : "#header-items .palette_hint")).toBeVisible();
  await look("every status item");
  await begins(visit, [{ ...TASTE, sidebar: "collapsed" }], { ...SETUP, header_items: [{ item: "label" }], strip_items: [{ item: "label" }] });
  await look("a narrow sidebar");
  await tell(page, [{ ...TASTE, sidebar: "closed" }]);
  await look("no sidebar");
  await tell(page, [{ ...TASTE, drawers_hidden: true }]);
  await look("drawers that are hidden");
  await tell(page, [{ ...TASTE, screen_reader_mode: true, minimum_contrast: true, phone_zoom: true }]);
  await tell(page, [{ type: "show", restoration: 1, session: "1", columns: 60, rows: 10 }]);
  await page.evaluate(() => gives("one\r\ntwo\r\n"));
  await page.clock.runFor(200);
  await look("screen reader mode");
  await tell(page, [TASTE]);
  const snapshot = "session.snapshot";
  await tell(page, [{ ...KEYS, commands: KEYS.commands.map((one) => (one.id === snapshot ? { ...one, keys: [{ key: "Alt+S", source: "settings", warnings: [] }] } : one)) }]);
  await page.locator("#terminal textarea").focus();
  await page.keyboard.press("Alt+s");
  await expect(page.locator("#picture")).toBeVisible();
  await look("Snapshot mode");
  await page.keyboard.press("Escape");
  await tell(page, [KEYS]);
  if (device.touch) {
    const key = page.locator('#key-row [data-key="Ctrl"]');
    await key.first().click();
    await look("a modifier of the key row that is armed");
    await key.first().click();
    await look("a modifier of the key row that is locked");
  }
}

/** The connection is lost: with the session in sight, over a panel, and for so long that nothing else is left. */
async function loses(visit: Visit): Promise<void> {
  const { page, look } = visit;
  await begins(visit);
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
  await look("a lost connection");
  await page.locator("#terminal textarea").focus();
  await page.keyboard.press("k");
  await expect(page.locator("#lost")).toHaveClass("flash");
  await look("a key that is pressed while the connection is lost");
  await page.clock.runFor(600);
  await expect(page.locator("#lost")).toHaveClass("");
  await reaches(visit, "links-panel");
  await look("a panel over a lost connection");
  await page.keyboard.press("Escape");
  await page.clock.runFor(600_000);
  await expect(page.locator("#terminal .xterm")).toHaveCount(0);
  await look("a web view that was emptied");
}

/** The sessions sheet, with its tabs, and the confirmations over it. */
async function list(visit: Visit): Promise<void> {
  const { page, look } = visit;
  await begins(visit);
  await reaches(visit, "list");
  await look("the sessions list");
  await page.locator("#search").fill("no such");
  await expect(page.locator("#search-said")).not.toBeEmpty();
  await look("a search that finds no session");
  // The second one is a session of another machine.
  await page.locator("#search").fill("");
  await page.locator("#search").press("ArrowDown");
  await page.locator("#search").press("Delete");
  await expect(page.locator("#delete-panel")).toBeVisible();
  await look("the confirmation of a Delete");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await commands(visit);
  await look("the command palette");
  await page.locator("#palette-search").fill("no such");
  await look("a search that finds no command");
  await page.keyboard.press("Escape");
  await keys(visit);
  await look("the key bindings");
  if (!visit.device.touch) {
    await page.locator("#keys-change").click();
    await look("a key binding that waits for its key");
    await page.keyboard.press("Escape");
    await page.locator("#keys-reset-all").click();
    await expect(page.locator("#rebind-panel")).toBeVisible();
    await look("the confirmation of a change to the keys");
  }
}

/** Settings, tab by tab, and the pairing of a browser that is started there. */
async function preferences(visit: Visit): Promise<void> {
  const { page, look } = visit;
  await begins(visit);
  await reaches(visit, "settings-panel");
  await look("this browser");
  await page.locator("#browser-rename").click();
  await look("this browser with a field for its new name");
  await page.keyboard.press("Escape");
  await tab(visit, "Notifications");
  await look("the notifications");
  await tell(page, [{ ...SETUP, notifications: false }]);
  await look("the notifications of a web monitor that sends none");
  await tab(visit, "Key row");
  await look("the key row's editor");
  await page.locator("#editor-row .button, #editor-row button").first().click();
  await look("a key that is picked in the editor");
  await tell(page, [{ ...TASTE, key_row: [] }]);
  await look("an editor whose row is empty");
  const every = await page.locator("#pane-key-row [data-key]").evaluateAll((all) => all.map((one) => (one as HTMLElement).dataset.key));
  await tell(page, [{ ...TASTE, key_row: every }]);
  await expect(page.locator("#editor-full")).toBeVisible();
  await look("an editor whose row has every key");
  await tell(page, [TASTE]);
  const [from, to] = [await middle(page, '#editor-row [data-key="Ctrl"]'), await middle(page, '#editor-row [data-key="Shift"]')];
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps: 4 });
  await expect(page.locator("#pane-key-row")).toHaveClass(/dragging/);
  await look("a key that is dragged in the editor");
  await page.mouse.up();
  await tab(visit, "Paired browsers");
  await look("the paired browsers");
  await page.locator("#browsers .card").first().click();
  await page.locator("#browsers .card").last().click();
  await page.locator("#browsers").getByRole("button", { name: "Rename" }).last().click();
  await look("the paired browsers, unfolded");
  await tab(visit, "Passkeys");
  await look("the passkeys");
  await page.locator("#passkey-name").fill("Phone");
  await look("a passkey that has a name");
  await page.locator("#passkey-add").click();
  await expect(page.locator("#passkey-waits")).not.toBeEmpty();
  await look("a passkey that the user's device is asked for");
  await reaches(visit, "pair-panel");
  await look("the pairing of a browser, with its code");
  await tell(page, [{ type: "pairing", pairing: { state: "check", address: ADDRESS, check_number: "249807", suggested_name: "Firefox, Linux" } }]);
  await look("the pairing of a browser, with its check number");
  await page.evaluate(() => ends());
  await look("the pairing of a browser over a lost connection");

  await page.addInitScript(() => Reflect.deleteProperty(globalThis, "PublicKeyCredential"));
  await begins(visit);
  await reaches(visit, "settings-panel");
  await tab(visit, "Passkeys");
  await expect(page.locator("#passkeys-unable")).toBeVisible();
  await look("a browser that has no passkeys");
}

/** The panels that write to the session and read from it. */
async function writes(visit: Visit): Promise<void> {
  const { page, device, look } = visit;
  const { phone, touch } = device;
  await begins(visit);
  await reaches(visit, "compose-panel");
  await look("the composer");
  await page.locator("#compose-text").fill("a draft");
  await look("the composer with a draft");
  await page.keyboard.press("Escape");
  await reaches(visit, "copy-panel");
  await look("the copy panel before its text is there");
  await snaps(page, ["one", "two", "three 三"], true);
  await look("the copy panel");
  await page.locator("#copy-boxes").check();
  await page.locator("#copy-grid").focus();
  await page.keyboard.press("Shift+ArrowRight");
  await page.keyboard.press("Shift+ArrowDown");
  await look("the copy panel with a rectangle that is marked");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  // The session of another machine.
  await tell(page, [selection("live", "controlling", { session: "2" })]);
  if (phone) {
    await page.locator("#terminal textarea").focus();
    await page.keyboard.press("Control+e");
  } else {
    await page.locator("#header-items .label").click();
  }
  await expect(page.locator("#annotations-drawer")).toBeVisible();
  await look("the annotations");
  await page.locator("#annotations-note").fill("another note");
  await look("a note that was changed");
  await page.locator("#annotations-colour").focus();
  await page.keyboard.press("ArrowRight");
  await look("a colour that was changed");
  await page.locator("#annotations-name").fill("another");
  await look("a name that was changed");
  await page.locator("#annotations-note").focus();
  for (const { id } of await asked(page, "annotations_set")) {
    await tell(page, [{ type: "result", id, error: { code: "unavailable", text: "Not connected" } }]);
  }
  await expect(page.locator("#annotations-says")).not.toBeEmpty();
  await look("annotations that could not be saved");
  if (!phone) {
    await page.locator("#sessions button").first().focus();
    await look("the keyboard outside of the session");
  }
}

/** The links dialog, its forms and its confirmation. */
async function links(visit: Visit): Promise<void> {
  const { page, look } = visit;
  await begins(visit);
  await reaches(visit, "links-panel");
  await look("the monitor links");
  await page.locator("#links-rows > *").nth(1).click();
  await look("a link that is lost");
  await page.locator("#links-rows > *").last().click();
  await look("a relay to pair with again");
  await page.locator("#links-forget").click();
  await expect(page.locator("#forget-panel")).toBeVisible();
  await look("the confirmation of a Forget");
  await page.keyboard.press("Escape");
  await page.locator("#links-edit").click();
  await look("the form of a relay that is edited");
  await page.locator("#links-cancel").click();
  await page.locator("#links-pair").click();
  await look("the form of a pairing with a relay");
  await page.locator("#links-submit").click();
  await look("the form of a pairing that lacks something");
  await page.locator("#links-address").fill("desk.lan:7222");
  await page.locator("#links-pin").fill("12345678");
  await page.locator("#links-submit").click();
  await expect(page.locator("#links-form-says")).not.toBeEmpty();
  await look("a pairing with a relay that is under way");
  await page.locator("#links-cancel").click();
  await tell(page, [{ type: "relays", rows: [relay(YAK, "yak", { commands: ["pair", "edit", "reconnect", "forget"] })], notice: false }]);
  await look("a link that was ended");
  await page.locator("#links-reconnect").click();
  const [{ id }] = await asked(page, "relay_reconnect");
  await tell(page, [{ type: "result", id, error: { code: "unavailable", text: "pair with it again first" } }]);
  await expect(page.locator("#links-said")).not.toBeEmpty();
  await look("a request of the links dialog that failed");
  await tell(page, [{ type: "relays", rows: [], notice: false }]);
  await look("no monitor links");
}

/** All of the walks. */
export const WALKS: Record<string, (visit: Visit) => Promise<void>> = { withoutView, ended, view, ways, loses, list, preferences, writes, links };
