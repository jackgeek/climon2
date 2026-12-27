// WSEL-10 at the Page layer (#1374): every state that a web view may be in,
// from a monitor that starts to a page that cannot draw. Every expectation
// is written from resolution #1137's table of monitor states, from the
// acceptance page's words for the take control screen and for retained
// history, and from the terminal monitor's strings, and what a page shows is
// read from the browser. The states are fed to the page where a real web
// monitor cannot be held in them. That one page's failure is no other's is
// shown with a real one.
//
// The bar of a lost connection is loss.spec.ts's and reconnect.spec.ts's.
import type { Page } from "@playwright/test";
import { choose, shows } from "../drawn";
import { PREFERENCES, asked, fed, feed, row, sessions, tell } from "../fed";
import { given, input } from "../given";
import { type Clocks, expect, test } from "../harness";
import { remembered, written } from "../memory";
import { signedIn } from "../pairing";
import { Program } from "../program";
import { resizeWindow } from "../room";
import { shown } from "../shown";

const WIDE = { width: 1280, height: 720 };
/** The phone of the ticket. */
const PHONE = { width: 390, height: 844 };

/** For how long a page keeps what it shows after it was last told something, in ms (WLOSS-05). */
const KEPT = 600_000;

const EMPTY = "No terminal content is available.";
const HERE = "This session is not controlled here.";
const ELSEWHERE = "This session is being viewed elsewhere.";
const TOO_LARGE = "This session's screen is too large to show here";

function monitor(starting: object | null = null, discovery_error: string | null = null): object {
  return { type: "monitor", starting, discovery_error, attention: 0 };
}

function selection(view: string, control: string | null = null, message: string | null = null): object {
  const session = view === "none" ? null : "1";
  return { type: "selection", session, view, control, message, older_omitted: false };
}

/** What may stand in the place of a session, or over it: each part's ID. */
const PLACES = ["vacant", "take-control", "too-large", "banner"];

/** A state of the web view: what the web monitor tells of it, and what the user sees. */
interface State {
  name: string;
  told: object[];
  /** The status, and the control text, of the selected session. */
  status: string;
  control: string;
  /** What is said in the session's place or over it, and in which of `PLACES`. */
  place?: { part: string; says: string[] };
  /** The buttons there. */
  buttons?: string[];
  /** What the header says is wrong. */
  error?: string;
}

const session = (status: string, state = "idle") => sessions([row("1", { title: "vim", status, state })]);
const listed = session("Idle");
const none = { ...sessions([]), gone: ["1"] };

const STATES: State[] = [
  {
    name: "starting",
    told: [none, monitor({ total: 3, ready: 1 }), selection("none")],
    status: "",
    control: "",
    place: { part: "vacant", says: ["Connecting to 3 sessions (1 ready)"] },
  },
  {
    name: "starting with one session, which is listed",
    told: [listed, monitor({ total: 1, ready: 0 }), selection("none")],
    status: "",
    control: "",
    place: { part: "vacant", says: ["Connecting to 1 session (0 ready)"] },
  },
  {
    name: "no sessions",
    told: [none, monitor(), selection("none")],
    status: "",
    control: "",
    place: { part: "vacant", says: ["No sessions to show."] },
  },
  {
    name: "no sessions and an incomplete list",
    told: [none, monitor(null, "the pass deadline passed"), selection("none")],
    status: "",
    control: "",
    place: { part: "vacant", says: ["No sessions to show.", "Discovery incomplete: the pass deadline passed"] },
  },
  {
    name: "none selected",
    told: [listed, monitor(), selection("none")],
    status: "",
    control: "",
    place: { part: "vacant", says: ["No session selected."] },
  },
  {
    name: "a session that starts",
    told: [session("Starting", "starting"), monitor(), selection("empty", null, "Starting")],
    status: "Starting",
    control: "",
    place: { part: "vacant", says: [EMPTY, "Starting"] },
  },
  {
    name: "a disconnected session with no history",
    told: [
      session("Disconnected", "disconnected"),
      monitor(null, "the pass deadline passed"),
      selection("empty", null, "Disconnected · Not reconnecting: Incompatible release"),
    ],
    status: "Disconnected",
    control: "",
    place: { part: "vacant", says: [EMPTY, "Disconnected · Not reconnecting: Incompatible release"] },
    // Nothing is wrong with the session that its place does not say.
    error: "Discovery incomplete: the pass deadline passed",
  },
  {
    name: "not controlled here",
    told: [listed, monitor(), selection("placeholder", "not_controlling", HERE)],
    status: "Idle",
    control: "Not controlling",
    place: { part: "take-control", says: [HERE] },
    buttons: ["Take control"],
  },
  {
    name: "viewed elsewhere",
    told: [listed, monitor(), selection("placeholder", "not_controlling", ELSEWHERE)],
    status: "Idle",
    control: "Not controlling",
    place: { part: "take-control", says: [ELSEWHERE] },
    buttons: ["Take control"],
  },
  {
    name: "acquiring",
    told: [listed, monitor(), selection("live", "acquiring")],
    status: "Idle",
    control: "Acquiring",
  },
  {
    name: "restoring",
    told: [listed, monitor(), selection("live", "restoring")],
    status: "Idle",
    control: "Restoring",
  },
  {
    name: "disconnected with history",
    told: [
      session("Disconnected", "disconnected"),
      monitor(),
      selection("history", "history", "Disconnected · Reconnecting... · read-only history"),
    ],
    status: "Disconnected",
    control: "Read-only",
    place: { part: "banner", says: ["Disconnected · Reconnecting... · read-only history"] },
  },
  {
    name: "finished",
    told: [
      session("Failed (exit 2)", "failed_exit"),
      monitor(),
      selection("history", "history", "Failed (exit 2) · read-only history"),
    ],
    status: "Failed (exit 2)",
    control: "Read-only",
    place: { part: "banner", says: ["Failed (exit 2) · read-only history"] },
  },
  {
    name: "too large",
    told: [listed, monitor(), selection("too_large", "controlling", TOO_LARGE)],
    status: "Idle",
    control: "Controlling",
    place: { part: "too-large", says: [TOO_LARGE] },
  },
];

/** The texts of the items named `ids` that are to be seen, each by its ID. */
function items(page: Page, ids: string[]): Promise<Record<string, string>> {
  return page.evaluate((ids) => {
    const seen = ids.map((id) => document.getElementById(id) as HTMLElement);
    const there = seen.filter((item) => item.getClientRects().length > 0 && item.textContent !== "");
    return Object.fromEntries(there.map((item) => [item.id, item.textContent as string]));
  }, ids);
}

/** Holds that `page` shows `state` and nothing of another, in the place of the session. */
async function places(page: Page, { name, place, buttons = [] }: State): Promise<void> {
  const there = await page.evaluate(
    (places) => places.filter((id) => (document.getElementById(id) as HTMLElement).getClientRects().length > 0),
    PLACES,
  );
  expect(there, name).toEqual(place ? [place.part] : []);
  if (place) {
    const part = page.locator(`#${place.part}`);
    const lines = await part.evaluate((part) => (part.querySelector("p") ?? part as HTMLElement).innerText.split("\n"));
    expect(lines, name).toEqual(place.says);
    await expect(part.getByRole("button"), name).toHaveText(buttons);
    // All of it is in the session's room, and is read there.
    const [inner, outer] = await Promise.all([part.boundingBox(), page.locator("#terminal").boundingBox()]);
    expect(inner?.x, name).toBeGreaterThanOrEqual(outer?.x ?? 0);
    expect((inner?.x ?? 0) + (inner?.width ?? 0), name).toBeLessThanOrEqual((outer?.x ?? 0) + (outer?.width ?? 0));
    expect(await part.evaluate((part) => part.scrollWidth <= part.clientWidth), name).toBe(true);
  }
}

test("WSEL-10: each state shows its agreed words and controls in the wide layout @all", async ({ page, web }) => {
  await fed(page, web, [...STATES[0].told, PREFERENCES]);
  await resizeWindow(page, WIDE.width, WIDE.height);
  for (const state of STATES) {
    await tell(page, state.told);
    await places(page, state);
    const { status, control, error, name } = state;
    const label = status ? "vim" : "No session selected";
    const said = Object.entries({ label, status, control, error }).filter(([, text]) => text);
    expect(await items(page, ["label", "status", "control", "error"]), name).toEqual(Object.fromEntries(said));
  }
});

test("WSEL-10: each state shows its agreed words and controls in the phone layout @all", async ({ page, web }) => {
  await page.setViewportSize(PHONE);
  await fed(page, web, [...STATES[0].told, PREFERENCES]);
  // The page opens on the sessions list, which lies over most of the session's place.
  await expect(page.locator("#search")).toBeVisible();
  for (const [told, says] of [
    [STATES[0].told, "Connecting to 3 sessions (1 ready)"],
    [STATES[2].told, "No sessions to show."],
    [STATES[3].told, "No sessions to show. Discovery incomplete: the pass deadline passed"],
    [STATES[4].told, ""],
  ] as const) {
    await tell(page, [...told]);
    await expect(page.locator("#search-said")).toHaveText(says);
  }
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  for (const state of STATES) {
    await tell(page, state.told);
    await places(page, state);
    const { status, name } = state;
    // It says nothing of a session that is controlled, which is as it should be.
    const control = state.control === "Controlling" ? "" : state.control;
    const label = status ? "vim" : "No session selected";
    const said = Object.entries({ label, status, control }).filter(([, text]) => text);
    const ids = ["strip-label", "strip-status", "strip-control"];
    const expected = Object.fromEntries(said.map(([id, text]) => [`strip-${id}`, text]));
    expect(await items(page, ids), name).toEqual(expected);
    // Whatever stands there, the way to the sessions is within reach.
    const way = page.getByRole("button", { name: "Sessions and commands" });
    await expect(way, name).toBeInViewport();
    expect((await way.boundingBox())?.height, name).toBeGreaterThanOrEqual(44);
  }
});

test("WSEL-10: in every state the keyboard reaches the session list and the state's own button, and types into no session @all", async ({ page, web }) => {
  for (const size of [WIDE, PHONE]) {
    await page.setViewportSize(size);
    // A user who comes to the page has the session at once (WSEL-03): the page takes no other by itself.
    await fed(page, web, [listed, selection("live", "controlling"), ...STATES[0].told, PREFERENCES]);
    for (const state of STATES) {
      const { name, told, buttons = [] } = state;
      await tell(page, told);
      await page.keyboard.press("Control+g");
      await expect(page.locator("#search"), name).toBeFocused();
      await page.keyboard.press("Escape");
      await expect(page.locator("#list"), name).toBeHidden();
      if (buttons.length > 0) {
        const button = page.getByRole("button", { name: buttons[0] });
        const before = (await asked(page, "session_take_control")).length;
        await button.focus();
        await page.keyboard.press("Enter");
        expect((await asked(page, "session_take_control")).length, name).toBe(before + 1);
      } else {
        await page.keyboard.type("lost");
      }
    }
    // What a session is sent is binary, and the page has none.
    const texts = await page.evaluate(() => sent.every((one) => typeof one === "string"));
    expect(texts).toBe(true);
  }
});

/** What a web view may send but what its session is sent (web view protocol, the messages of a web view). */
const MESSAGES = [
  "ack",
  "acted",
  "attention_jump",
  "binding_remove",
  "binding_reset",
  "browser_rename",
  "browser_revoke",
  "browser_mute",
  "hello",
  "pairing_approve",
  "pairing_cancel",
  "pairing_start",
  "passkey_begin",
  "preference_set",
  "relay_disconnect",
  "relay_edit",
  "relay_forget",
  "relay_pair",
  "relay_reconnect",
  "report",
  "session_acknowledge",
  "session_delete",
  "session_select",
  "session_take_control",
  "snapshot_take",
  "toast_blocked",
  "toast_dismissed",
  "toast_shown",
];

test("WSEL-10: no button of the page stops the web monitor, in name or in what it asks for", async ({ page, web }) => {
  const asks = new Set<string>();
  const names = new Set<string>();
  const http: string[] = [];
  for (const size of [WIDE, PHONE]) {
    for (const state of [STATES[2], STATES[7], STATES[12]]) {
      await page.setViewportSize(size);
      await fed(page, web, [PREFERENCES, ...state.told, { type: "browsers", browsers: [BROWSER], passkeys: [] }]);
      await expect(page.locator("#load-screen")).toBeHidden();
      const count = await page.locator("#view button").count();
      page.on("request", (request) => http.push(`${request.method()} ${new URL(request.url()).pathname}`));
      for (let at = 0; at < count; at += 1) {
        const button = page.locator("#view button").nth(at);
        // One that asks for the page anew, or signs it out, ends this page and nothing else.
        const [id, name] = await button.evaluate((button) => [
          button.id,
          // A row's button has its session's own texts, and one of the key row
          // or of its editor is called what its key is, as `End`.
          button.closest("li") || button.dataset.key ? "" : (button.getAttribute("aria-label") ?? (button.textContent as string)),
        ]);
        // The way to the end of a kept history (#2211) ends nothing. It is pressed as every other is.
        if (id !== "live" || name !== "↓ End") {
          names.add(name);
        }
        if (!["lost-reload", "browser-forget"].includes(id)) {
          await button.evaluate((button) => (button as HTMLButtonElement).click());
        }
      }
      const sent = await page.evaluate(() => globalThis.sent.map((one) => JSON.parse(one).type as string));
      sent.forEach((type) => asks.add(type));
      page.removeAllListeners("request");
    }
  }
  for (const type of asks) {
    expect(MESSAGES).toContain(type);
  }
  // It pressed something: the page did ask.
  expect(asks.size).toBeGreaterThan(5);
  for (const name of names) {
    expect(name).not.toMatch(/\b(stop|exit|quit|shut ?down|end)\b/i);
  }
  expect(http).toEqual([]);
  expect(web.runs()).toBe(true);
});

/** The browser that shows the page, as the web monitor lists it. */
const BROWSER = {
  id: "5f2c91ab",
  name: "Chrome, Linux",
  address: "http://localhost:7280",
  paired: 1_890_000_000,
  last_used: 1_890_000_000,
  views: 1,
  since: 1_890_000_000,
  notifications: false,
  notifications_working: false,
  notifications_ended: false,
  hide_names: false,
};

const TITLE = "This page cannot draw.";

/** Holds that `page` says that it cannot draw, offers Reload with the keyboard on it, and has nothing of the web view left. */
async function cannotDraw(page: Page): Promise<void> {
  await expect(page.getByRole("alert", { name: TITLE })).toBeVisible();
  const reload = page.getByRole("button", { name: "Reload" });
  await expect(reload).toBeFocused();
  expect((await reload.boundingBox())?.height).toBeGreaterThanOrEqual(44);
  await expect(page.locator("#view")).toHaveCount(0);
  await expect(page.locator(".xterm")).toHaveCount(0);
  for (const part of ["#pairing", "#out-of-date", "#not-secure"]) {
    await expect(page.locator(part)).toBeHidden();
  }
}

/**
 * Has the browser of `page` tell the page of an error in a timer or a frame,
 * as a browser does, from the next page it loads on. The test's clock runs
 * both itself, and would keep the error for the test.
 */
async function tells(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const told =
      (run: (...given: unknown[]) => void) =>
      (...given: unknown[]) => {
        try {
          run(...given);
        } catch (error) {
          reportError(error);
        }
      };
    const [timer, frame] = [window.setTimeout, window.requestAnimationFrame];
    window.setTimeout = ((run: () => void, ...rest: number[]) => timer(told(run), ...rest)) as never;
    window.requestAnimationFrame = (run) => frame(told(run as () => void));
  });
}

/** Takes from the browser of `page` what its script puts rows into the document with. */
function breaks(page: Page): Promise<void> {
  return page.evaluate(() => {
    Element.prototype.replaceChildren = undefined as never;
  });
}

/** Lets time pass until `page` says that it cannot draw. */
async function fails(page: Page, clocks: Clocks): Promise<void> {
  await expect
    .poll(async () => {
      await clocks.advance(20);
      return page.locator("#cannot-draw").isVisible();
    })
    .toBe(true);
}

test("WSEL-10: a page that cannot draw says so and offers Reload, and neither the web monitor nor another page is affected @all", async ({ page, context, web, clocks, used }) => {
  await tells(page);
  const first = await shown(page, web, clocks, used);
  const other = await context.newPage();
  await other.goto(web.address);
  await signedIn(other);
  const second = await Program.start(web, "Second", used);
  await second.writes("there");
  await choose(other, "Second");
  await shows(other, clocks, "there");
  await page.bringToFront();
  await choose(page, "Fixture");
  await shows(page, clocks, "ready");

  let loads = 0;
  let sockets = 0;
  page.on("domcontentloaded", () => {
    loads += 1;
  });
  page.on("websocket", () => {
    sockets += 1;
  });
  used.sessionText("BROKEN-ROW");
  await breaks(page);
  await first.writes("\r\nBROKEN-ROW");
  await fails(page, clocks);
  await cannotDraw(page);
  expect(await page.content()).not.toContain("BROKEN-ROW");
  await page.keyboard.type("lost");

  // The other page draws and types on, and the web monitor goes on.
  await other.bringToFront();
  await second.writes("\r\nstill");
  await shows(other, clocks, "still");
  await other.keyboard.type("b");
  await second.gets("b");
  expect(web.runs()).toBe(true);

  // The page does nothing more by itself, for however long, and seen again neither.
  await clocks.advance(10 * 60_000);
  await page.bringToFront();
  await clocks.advance(60_000);
  await cannotDraw(page);
  expect([loads, sockets]).toEqual([0, 0]);
  expect(await first.got()).toBe("");
  // For the web monitor it was a page that was lost: the session is free.
  await expect.poll(() => web.controlled(first.session)).toBe(false);

  await page.keyboard.press("Enter");
  await signedIn(page);
  expect(loads).toBe(1);
  await expect(page.locator("#cannot-draw")).toBeHidden();
});

test("WSEL-10: a page that cannot draw its lists, or cannot begin to draw at all, says so too @all", async ({ page, web, clocks }) => {
  await tells(page);
  await fed(page, web, [...STATES[4].told, PREFERENCES]);
  await breaks(page);
  await tell(page, [session("Running", "running")]);
  await fails(page, clocks);
  await cannotDraw(page);
  const before = await page.evaluate(() => sent.length);
  await page.keyboard.type("lost");
  await page.keyboard.press("Control+g");
  expect(await page.evaluate(() => sent.length)).toBe(before);

  // The terminal cannot be put on the page.
  await page.goto(web.address);
  await page.getByRole("heading", { name: "Pair this browser" }).waitFor();
  await page.evaluate(() => {
    Document.prototype.createDocumentFragment = undefined as never;
  });
  await feed(page, [...STATES[4].told, PREFERENCES]);
  await fails(page, clocks);
  await cannotDraw(page);

  // Nothing of the web view can be made.
  await page.goto(web.address);
  await page.getByRole("heading", { name: "Pair this browser" }).waitFor();
  await page.evaluate(() => {
    globalThis.ResizeObserver = undefined as never;
  });
  await expect(feed(page, [])).rejects.toThrow();
  await fails(page, clocks);
  await cannotDraw(page);
});

test("WSEL-10: an error of another script, and a notice of the browser's, leave the page as it is @all", async ({ page, web, clocks }) => {
  await given(page, web, "ready");
  await shows(page, clocks, "ready");
  await page.evaluate(() => {
    dispatchEvent(new ErrorEvent("error", { message: "ResizeObserver loop completed with undelivered notifications." }));
    dispatchEvent(new ErrorEvent("error", { filename: "chrome-extension://abc/content.js", error: new Error("theirs") }));
  });
  await clocks.advance(1_000);
  await expect(page.locator("#cannot-draw")).toBeHidden();
  await page.locator("#terminal .xterm-screen").click();
  await page.keyboard.type("a");
  await expect.poll(() => input(page)).toEqual(["input a"]);
  // The page draws with elements alone. It has no graphics context that a browser could take from it.
  await expect(page.locator("canvas")).toHaveCount(0);
});

test("WSEL-10: a page that cannot draw while its connection is lost keeps its Reload, however long it is left, and leaves nothing to fail when its user leaves @all", async ({ page, web, clocks }) => {
  await tells(page);
  await fed(page, web, [...STATES[4].told, PREFERENCES]);
  await page.evaluate(() => ends(4001));
  await expect(page.locator("#lost")).toBeVisible();
  await breaks(page);
  await page.keyboard.press("Control+s");
  await fails(page, clocks);
  await cannotDraw(page);
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await clocks.advance(KEPT);
  await cannotDraw(page);
  await expect(page.locator("#lost")).toHaveCount(0);
  await page.evaluate(() => {
    document.body.replaceChildren = () => document.body.classList.add("left");
    dispatchEvent(new PageTransitionEvent("pagehide"));
  });
  await expect(page.locator("body")).toHaveClass("left");
  expect(errors).toEqual([]);
});

/** Has the browser drop what the recording of the test keeps of the document of `page`: the last text of each of its nodes. */
function unrecorded(page: Page): Promise<void> {
  return page.evaluate(() => {
    const nodes = document.createNodeIterator(document);
    for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
      for (const key of Object.getOwnPropertySymbols(node)) {
        if (key.description?.startsWith("__playwright_snapshot")) {
          Reflect.deleteProperty(node, key);
        }
      }
    }
  });
}

test("WSEL-10: what is said in the place of a session is gone once the page is emptied @all", async ({ page, web, used, browserName }) => {
  const said = ["Incompatible garnet", "cannot read garnet"];
  said.forEach((text) => used.sessionText(text));
  await fed(page, web, [
    session("Unavailable", "unavailable"),
    monitor({ total: 3, ready: 1 }, said[1]),
    selection("empty", null, `Unavailable · Not reconnecting: ${said[0]}`),
    PREFERENCES,
  ]);
  // An expectation of a text would leave that text in the browser's memory.
  await expect(page.locator("#vacant")).toBeVisible();
  expect(await written(page, said)).toEqual(said);
  await page.evaluate(() => ends());
  await page.clock.runFor(KEPT);
  await expect(page.locator("#lost-retry")).toBeFocused();
  expect(await written(page, [...said, "Connecting to"])).toEqual([]);
  await unrecorded(page);
  expect(browserName === "chromium" ? await remembered(page, said) : []).toEqual([]);
});
