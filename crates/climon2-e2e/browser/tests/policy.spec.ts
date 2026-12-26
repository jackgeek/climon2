// The page under the content security policy that every answer carries
// (#1331, #1367; resolution #1014, items 7 to 10): the page as it ships
// breaks none of it and asks no address but the web monitor's for anything,
// the policy does refuse what it is there to refuse, and what the browser
// refuses is reported to the web monitor on the page's own connection.
//
// WREQ-11 has every panel open, and notifications on from the first part.
// `PARTS` is what a user does in a web view that is signed in and shows a
// session. A ticket that adds a panel adds a part: the scenario fails when a
// dialog or a tab of the document was never open. It runs every part at
// `localhost` and through the transport stand-in, in all three browsers.
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import type { Used } from "../blanket";
import { choose, shows } from "../drawn";
import { asks } from "../full-screen";
import { type Clocks, expect, test } from "../harness";
import { cards, dialog, settings, starts } from "../paired";
import { pair } from "../pairing";
import { SETTINGS } from "../panels";
import { Asked, POLICY, keepViolations, recorded, violations } from "../policy";
import { Program } from "../program";
import { standIn } from "../push";
import { CLEAR } from "../shown";
import { carried } from "../transport";
import type { WebMonitor } from "../web-monitor";

declare global {
  /** The IDs of the dialogs, and of the tabs' panels, that were open. */
  var opened: Set<string>;
}

/** The host of the browser's push service. No name server knows a name in `.invalid` (RFC 6761). */
const PUSH = "push.invalid";
test.use({ settings: [`web.notifications.extra_push_hosts = ["${PUSH}"]`] });

/** The dialogs of the document, the panels of its tabs, and the annotations. */
const PANELS = '#view > [role="dialog"], [id^="pane-"], #annotations-drawer';

/** Has `page` note which of the panels are shown at any time from now on. */
async function notes(page: Page): Promise<void> {
  await page.evaluate((panels) => {
    globalThis.opened = new Set();
    const looks = () => {
      for (const one of document.querySelectorAll(panels)) {
        if (one.checkVisibility()) {
          opened.add(one.id);
        }
      }
    };
    new MutationObserver(looks).observe(document, { subtree: true, attributes: true, attributeFilter: ["hidden"] });
  }, PANELS);
}

/** Has `web` remember a relay whose link its user ended, so that it is dialled by nobody. */
async function remembers(web: WebMonitor, name: string): Promise<void> {
  const record = {
    name,
    address: "127.0.0.1:9",
    relay_public_key: "01".repeat(32),
    public_key: "02".repeat(32),
    private_key: "03".repeat(32),
    paired_at: 1_890_000_000,
    last_linked_at: null,
    disconnected: true,
    forgotten_by_relay: false,
  };
  const links = join(web.home, "links");
  await mkdir(links, { mode: 0o700, recursive: true });
  await writeFile(join(links, "relays.json"), JSON.stringify({ version: 1, relays: [record] }), { mode: 0o600 });
}

/** What a user does in a web view, a part at a time. */
const PARTS: { name: string; use: (page: Page, clocks: Clocks, web: WebMonitor, used: Used) => Promise<void> }[] = [
  {
    // They stay on for all of the parts below. The browser's push service is the test's.
    name: "notifications are turned on",
    async use(page) {
      await settings(page, "Notifications");
      const on = page.locator("#notifications-on");
      await on.click();
      await expect(on).toHaveAttribute("aria-checked", "true");
      await page.locator("#close-settings").click();
      await expect(page.locator("#settings-panel")).toBeHidden();
    },
  },
  {
    name: "the session takes what is typed",
    async use(page) {
      await page.locator("#terminal").click();
      await page.keyboard.type("hello");
    },
  },
  {
    name: "the window is made smaller",
    async use(page) {
      await page.setViewportSize({ width: 700, height: 400 });
      await expect.poll(() => page.evaluate(() => window.innerWidth)).toBe(700);
    },
  },
  {
    name: "the sessions list is opened, searched and closed",
    async use(page) {
      await page.locator("#open-list").click();
      await expect(page.locator("#list")).toBeVisible();
      // Each row is coloured by the script, which the policy allows.
      await expect(page.locator("#list-rows li")).toHaveCount(1);
      await page.locator("#search").fill("fix");
      await expect(page.locator("#list-rows li")).toHaveCount(1);
      await page.locator("#search").fill("");
      await page.locator("#close-list").click();
      await expect(page.locator("#list")).toBeHidden();
    },
  },
  {
    name: "the annotations drawer is opened, dragged, filled and closed",
    async use(page) {
      // Its height, its texts and the colour of its edge are the script's.
      await page.keyboard.press("Control+e");
      await expect(page.locator("#annotations-name")).toBeFocused();
      const { x, y } = (await page.locator("#annotations-edge").boundingBox()) as { x: number; y: number };
      await page.mouse.move(x + 100, y + 4);
      await page.mouse.down();
      await page.mouse.move(x + 100, y - 20);
      await page.mouse.up();
      await page.keyboard.type("api");
      await expect(page.locator("#revert-name")).toBeVisible();
      await page.locator("#revert-name").click();
      await page.keyboard.press("Escape");
      await expect(page.locator("#annotations-drawer")).toBeHidden();
    },
  },
  {
    name: "the phone layout, its strip and each tab of its sheet are used",
    async use(page) {
      await page.setViewportSize({ width: 390, height: 700 });
      // The strip has the colour of the session, which the script gives it.
      await expect(page.locator("#strip-label")).toHaveText("Fixture");
      await page.locator("#strip-sessions").click();
      for (const tab of ["Commands", "Keys", "Sessions"]) {
        await page.getByRole("tab", { name: tab }).click();
        await expect(page.getByRole("tabpanel", { name: tab })).toBeVisible();
      }
      await expect(page.locator("#list-rows li")).toHaveCount(1);
      await page.locator("#scrim").click({ position: { x: 100, y: 20 } });
      await expect(page.locator("#list")).toBeHidden();
      await page.setViewportSize({ width: 700, height: 400 });
      await expect(page.locator("#header")).toBeVisible();
    },
  },
  {
    name: "a dialog and the docked list are walked with Tab and closed by a tap outside and Escape",
    async use(page) {
      await page.setViewportSize({ width: 390, height: 700 });
      await page.locator("#strip-sessions").click();
      await page.getByRole("tab", { name: "Commands" }).click();
      await page.setViewportSize({ width: 700, height: 400 });
      await expect(page.getByRole("dialog", { name: "Commands" })).toHaveCSS("border-radius", "10px");
      await page.keyboard.press("Tab");
      await page.locator("#scrim").click({ position: { x: 10, y: 390 } });
      await expect(page.locator("#list")).toBeHidden();
      await page.keyboard.press("Control+g");
      await expect(page.getByRole("dialog", { name: "Sessions" })).toBeVisible();
      await page.keyboard.press("Shift+Tab");
      await page.keyboard.press("Escape");
      await expect(page.locator("#list")).toBeHidden();
    },
  },
  {
    name: "the confirmation of a Delete is opened over the list and by itself, and closed",
    async use(page) {
      const confirmation = page.getByRole("dialog", { name: "Delete session" });
      await page.keyboard.press("Control+g");
      await page.keyboard.press("Delete");
      // The script gives the status its colours.
      await expect(confirmation.locator("#delete-status")).not.toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
      await page.keyboard.press("ArrowRight");
      await page.keyboard.press("Escape");
      await expect(confirmation).toBeHidden();
      await page.keyboard.press("Escape");
      await page.locator("#sessions button").focus();
      await page.keyboard.press("Delete");
      await confirmation.getByRole("button", { name: "Cancel" }).click();
      await expect(confirmation).toBeHidden();
      await expect(page.locator("#sessions button")).toHaveCount(1);
    },
  },
  {
    // The terminal writes the size into styles of its own.
    name: "the session's text is made larger and smaller",
    async use(page) {
      const rows = page.locator("#terminal .xterm-rows");
      await page.locator("#larger-font").click();
      await expect(rows).toHaveCSS("font-size", "14px");
      await page.locator("#smaller-font").click();
      await expect(rows).toHaveCSS("font-size", "13px");
    },
  },
  {
    name: "the page fills the screen and leaves it again",
    async use(page) {
      const button = page.locator("#full-screen");
      await asks(page, () => button.click());
      await expect(button).toHaveAttribute("aria-pressed", "true");
      await button.click();
      await expect(button).toHaveAttribute("aria-pressed", "false");
      await expect.poll(() => page.evaluate(() => window.innerWidth)).toBe(700);
    },
  },
  {
    name: "Settings is opened in both layouts and each of its tabs is visited",
    async use(page) {
      await page.locator("#settings").click();
      for (const { name, shows } of SETTINGS) {
        await page.getByRole("tab", { name, exact: true }).click();
        await expect(page.locator(shows)).toBeVisible();
      }
      await page.setViewportSize({ width: 390, height: 700 });
      await expect(page.getByRole("tabpanel", { name: "Passkeys" })).toBeVisible();
      await page.keyboard.press("Home");
      await expect(page.locator("#browser-id")).toBeVisible();
      await page.locator("#close-settings").click();
      await expect(page.locator("#settings-panel")).toBeHidden();
      await page.setViewportSize({ width: 700, height: 400 });
      await expect(page.locator("#header")).toBeVisible();
    },
  },
  {
    // The cards are made by the script, and the dialog of a pairing lies over Settings.
    name: "this browser is renamed in the list of paired browsers, and a pairing is started and cancelled",
    async use(page, clocks, web, used) {
      await settings(page, "Paired browsers");
      const card = page.locator("#browsers > li");
      await expect(card).toHaveCount(1);
      await card.locator(".card").click();
      await expect(card.locator("dd").first()).toHaveText(/^[0-9a-f]{8}$/);
      await card.getByRole("button", { name: "Rename" }).click();
      await card.getByRole("textbox", { name: "New name" }).fill("Renamed");
      await card.getByRole("button", { name: "Save" }).click();
      await expect(cards(page, "Renamed")).toHaveCount(1);
      await page.getByRole("tab", { name: "This browser", exact: true }).click();
      await expect(page.locator("#browser-name")).toHaveText("Renamed");
      await page.getByRole("tab", { name: "Paired browsers", exact: true }).click();
      await starts(page, used);
      await dialog(page).getByRole("button", { name: "Cancel", exact: true }).click();
      await expect(dialog(page)).toBeHidden();
      await expect(page.locator("#said")).toHaveText("No browser was paired: it was cancelled.");
      await page.locator("#close-settings").click();
      await expect(page.locator("#settings-panel")).toBeHidden();
    },
  },
  {
    // The browser is asked for a passkey under the permissions policy that
    // the page came with. Chromium has no device here, and says so at once:
    // under a policy that forbade passkeys it would answer that it is not
    // allowed. Firefox would wait for a device, and Playwright's WebKit has
    // no passkeys.
    name: "the passkeys are shown, and Chromium is asked for a new one",
    async use(page) {
      await settings(page, "Passkeys");
      await expect(page.locator("#passkeys-summary")).toHaveText(/^No passkeys\./);
      if (page.context().browser()?.browserType().name() === "chromium") {
        await page.getByRole("textbox", { name: "Name" }).fill("Phone");
        await page.getByRole("button", { name: "Add a passkey" }).click();
        await expect(page.locator("#said")).toHaveText("This browser could not have a passkey made here.");
      }
      await page.locator("#close-settings").click();
      await expect(page.locator("#settings-panel")).toBeHidden();
    },
  },
  {
    name: "a command is run from the palette, and a change of the keys is asked for and cancelled",
    async use(page) {
      await page.keyboard.press("Control+p");
      await page.locator("#palette-search").fill("Key bindings");
      await page.keyboard.press("Enter");
      await expect(page.locator("#pane-keys")).toBeVisible();
      await page.locator("#keys-change").click();
      await page.keyboard.press("Escape");
      await page.locator("#keys-reset-all").click();
      await expect(page.locator("#rebind-panel")).toBeVisible();
      await page.locator("#rebind-cancel").click();
      await expect(page.locator("#rebind-panel")).toBeHidden();
      await page.locator("#close-list").click();
      await expect(page.locator("#list")).toBeHidden();
    },
  },
  {
    // Its height is the script's.
    name: "a text is composed and sent",
    async use(page) {
      await page.locator("#compose").click();
      await page.locator("#compose-text").fill("one\ntwo");
      await page.locator("#compose-insert").click();
      await expect(page.locator("#compose-panel")).toBeHidden();
    },
  },
  {
    // The rows, and the rectangle that is marked, have their places from the script.
    name: "a rectangle of the session's text is marked in the copy panel",
    async use(page) {
      await page.locator("#copy").click();
      await expect(page.locator("#copy-text")).toHaveValue(/ready/);
      await page.locator("#copy-boxes").check();
      await page.locator("#copy-grid").focus();
      await page.keyboard.press("Shift+ArrowRight");
      await expect(page.locator("#copy-mark")).toBeVisible();
      await page.locator("#close-copy").click();
      await expect(page.locator("#copy-panel")).toBeHidden();
    },
  },
  {
    name: "the monitor links are opened, with a pairing's form and the confirmation of a Forget",
    async use(page, _clocks, web) {
      await remembers(web, "yak");
      await page.keyboard.press("Control+p");
      await page.locator("#palette-search").fill("Monitor links");
      await page.keyboard.press("Enter");
      await expect(page.locator("#links-rows .relay")).toHaveCount(1);
      await page.locator("#links-pair").click();
      await expect(page.locator("#links-pin")).toBeVisible();
      await page.locator("#links-cancel").click();
      await page.locator("#links-forget").click();
      await expect(page.locator("#forget-panel")).toBeVisible();
      await page.locator("#forget-cancel").click();
      await expect(page.locator("#forget-panel")).toBeHidden();
      await page.locator("#close-links").click();
      await expect(page.locator("#links-panel")).toBeHidden();
    },
  },
  {
    // The script gives a toast its place, its width and the colour of a name.
    name: "a toast shows over the session and is dismissed",
    async use(page, _clocks, web, used) {
      const other = await Program.start(web, "Toasted", used);
      await other.writes("\x1b]7501;state=idle\x1b\\");
      await expect(page.locator("#toast-rest")).toHaveText("Toasted");
      await page.locator("#toast-dismiss").click();
      await expect(page.locator("#toast")).toBeHidden();
    },
  },
  {
    // While the connection is lost the page can report nothing, and once it
    // is back the page reports only what is refused from then on. So what
    // was broken in between is read here.
    name: "the connection is lost, the bar shows, flashes, tries and says more, and the page connects again",
    async use(page, clocks, web) {
      process.kill(web.pid, "SIGSTOP");
      try {
        // Nothing comes for 15 seconds of the page's clock alone. What was
        // on its way when the web monitor stopped may still arrive, and the
        // 15 seconds begin again with it.
        await expect(async () => {
          await page.clock.runFor(15_000);
          expect(await page.locator("#lost-trying").isVisible()).toBe(true);
        }).toPass();
        await page.locator("#terminal").click();
        await page.keyboard.type("k");
        await expect(page.locator("#lost")).toHaveClass("flash");
        await page.clock.runFor(600);
        await expect(page.locator("#lost")).toHaveClass("");
        await page.locator("#open-list").click();
        await expect(page.locator("#list")).toBeVisible();
        await page.keyboard.press("Escape");
        await expect(page.locator("#list")).toBeHidden();
        await page.clock.runFor(30_000);
        await expect(page.locator("#lost-reload")).toBeVisible();
        await page.setViewportSize({ width: 390, height: 700 });
        await expect(page.locator("#lost-reload")).toBeInViewport({ ratio: 1 });
        await page.setViewportSize({ width: 700, height: 400 });
        await expect(page.locator("#header")).toBeVisible();
      } finally {
        process.kill(web.pid, "SIGCONT");
      }
      // The browser says that the network is back: the page tries at once.
      await page.evaluate(() => dispatchEvent(new Event("online")));
      await expect(page.locator("#lost")).toBeHidden();
      expect(await violations(page)).toEqual([]);
      await shows(page, clocks, "ready");
    },
  },
];

/**
 * WREQ-11 at `address`, one of the web monitor's: the page is loaded and
 * paired, shows a session and is used in every part, and has asked nothing
 * of any other address and broken none of its policy.
 */
async function used(
  page: Page,
  web: WebMonitor,
  clocks: Clocks,
  used: Used,
  address: string,
): Promise<void> {
  const origin = new URL(address).origin;
  const asked = new Asked(page);
  await keepViolations(page);
  // Chromium fetches no worker from the transport stand-in, for whose
  // certificate nothing vouches. There the page subscribes by itself, as in a
  // browser that needs no worker. At `localhost` the worker runs.
  const unvouched = address !== web.address && page.context().browser()?.browserType().name() === "chromium";
  await standIn(page, "granted", unvouched, `https://${PUSH}/push/stand-in`);
  const program = await Program.start(web, "Fixture", used);
  await program.writes("ready");

  const response = await page.goto(address);
  expect(response?.headers()["content-security-policy"]).toBe(POLICY);
  await pair(page, web, clocks, used, address);
  await choose(page, "Fixture");
  await shows(page, clocks, "ready");
  await notes(page);
  for (const part of PARTS) {
    await test.step(part.name, () => part.use(page, clocks, web, used));
  }
  // Every panel was open, and notifications are still on.
  const all = await page.locator(PANELS).evaluateAll((all) => all.map(({ id }) => id));
  expect(all.length).toBeGreaterThan(10);
  const opened = await page.evaluate(() => [...globalThis.opened]);
  expect(all.filter((id) => !opened.includes(id))).toEqual([]);
  await settings(page, "Notifications");
  await expect(page.locator("#notifications-on")).toHaveAttribute("aria-checked", "true");

  // The control: the browser refuses to turn text into markup, and tells
  // the page so. Violations are told in order, so once this one has
  // arrived, any that the page caused before it has arrived too.
  const refused = await page.evaluate(() => {
    try {
      document.createElement("div").innerHTML = "<b>text</b>";
      return false;
    } catch {
      return true;
    }
  });
  expect(refused).toBe(true);
  await expect.poll(() => violations(page)).toEqual(["require-trusted-types-for"]);

  // Its socket opened under `connect-src 'self'`, at this address, and the
  // control is the one thing it had to report there. The web monitor has
  // that one record, so the reports do arrive.
  const socket = `${origin.replace(/^http/, "ws")}/socket?build=`;
  expect(asked.sockets.length).toBeGreaterThan(0);
  for (const opened of asked.sockets) {
    expect(opened.startsWith(socket), opened).toBe(true);
  }
  const control = 'directive="require-trusted-types-for" blocked="trusted-types-sink"';
  await expect.poll(() => recorded(web)).toEqual([`policy violation reported ${control}`]);
  expect(asked.reports.map(({ directive }) => directive)).toEqual(["require-trusted-types-for"]);
  // Every request went to this address of the web monitor.
  expect(asked.elsewhere(origin)).toEqual([]);
  expect(asked.addresses.length).toBeGreaterThan(5);
}

test("WREQ-11 the page asks only the web monitor and breaks none of its policy @all", async ({
  page,
  web,
  clocks,
  used: kept,
}) => {
  await used(page, web, clocks, kept, web.address);
});

carried()(
  "WREQ-11 through a transport the page asks only the web monitor and breaks none of its policy @all",
  async ({ page, web, clocks, used: kept, transport }) => {
    await used(page, web, clocks, kept, `${transport.address}/`);
  },
);

/** The directives of a policy that allows a style only from the page's own stylesheet. */
const WITHOUT_INLINE_STYLES = POLICY.replace("style-src 'self' 'unsafe-inline'", "style-src 'self'");

test("WREQ-12 without the permission for inline styles xterm.js does not draw a session as it is", async ({
  page,
  web,
  clocks,
  used: kept,
}) => {
  expect(WITHOUT_INLINE_STYLES).not.toBe(POLICY);
  // The document comes with the policy that the permission is taken from.
  // Chromium takes a document that a test answers for as one from far
  // away, and lets it reach this machine only with this permission.
  await page.context().grantPermissions(["local-network-access"]);
  await page.route(web.address, async (route) => {
    const response = await route.fetch();
    const headers = { ...response.headers(), "content-security-policy": WITHOUT_INLINE_STYLES };
    await route.fulfill({ response, headers });
  });
  await keepViolations(page);
  const program = await Program.start(web, "Fixture", kept);
  await program.writes(`${CLEAR}\x1b[31mred\x1b[0m ready`);
  await pair(page, web, clocks, kept);
  await choose(page, "Fixture");
  const text = page.locator("#terminal .xterm-rows span", { hasText: "red" });
  await expect
    .poll(async () => {
      await clocks.advance(20);
      return text.count();
    })
    .toBe(1);

  // This is where the test fails, on purpose, once xterm.js writes no
  // style into the page any more: take 'unsafe-inline' out of the policy
  // then (ADR 0021), and this test with it.
  const broken = await violations(page);
  expect(broken, "xterm.js no longer needs the permission for inline styles").not.toEqual([]);
  expect([...new Set(broken)]).toEqual(["style-src-elem"]);
  // The letters that the program made red are not drawn red.
  const colour = await text.evaluate((part) => getComputedStyle(part).color);
  expect(colour).not.toBe("rgb(204, 0, 0)");
});

test("WREQ-17 a violation is reported on the page's connection and shown nowhere", async ({
  page,
  web,
  clocks,
  used: kept,
}) => {
  const asked = new Asked(page);
  await keepViolations(page);
  await pair(page, web, clocks, kept);
  const origin = new URL(web.address).origin;
  const before = await page.locator("body").innerText();

  // The page breaks its policy twice in one way and once in another: it
  // plays something, twice, and frames something. The address of each is
  // the web monitor's own, with control characters and more after its
  // origin.
  const rest = "/not\u0007\u001b[31m-kept\r\n/anywhere?named=nowhere";
  for (const [kind, broken] of [
    ["audio", ["media-src"]],
    ["audio", ["media-src", "media-src"]],
    ["iframe", ["media-src", "media-src", "frame-src"]],
  ] as const) {
    await page.evaluate(
      ([kind, address]) => {
        const element = document.createElement(kind);
        element.hidden = true;
        element.setAttribute("src", address);
        document.body.append(element);
      },
      [kind, `${origin}${rest}`],
    );
    await expect.poll(() => violations(page)).toEqual(broken);
  }
  await page.evaluate(() => {
    for (const element of document.querySelectorAll("body > audio, body > iframe")) {
      element.remove();
    }
  });

  // Each is reported on the connection that signed in, with the origin
  // alone, and nothing is asked of any other address.
  const socket = asked.sockets[asked.sockets.length - 1];
  const report = (directive: string) => ({ directive, blocked: origin, socket });
  await expect
    .poll(() => asked.reports)
    .toEqual([report("media-src"), report("media-src"), report("frame-src")]);
  expect(asked.elsewhere(origin)).toEqual([]);

  // The log holds one record for each case.
  const listed = ["media-src", "frame-src"].map(
    (directive) => `policy violation reported directive="${directive}" blocked="${origin}"`,
  );
  await expect.poll(() => recorded(web)).toEqual(listed);
  // The web view shows nothing of it.
  expect(await page.locator("body").innerText()).toBe(before);
  await expect(page.locator("#error")).toBeEmpty();
  await expect(page.getByRole("alert").filter({ hasText: /\S/ })).toHaveCount(0);

  // The repeated one is a number, which leaves when the web monitor's
  // minute is over, whether or not the page is still connected then.
  await web.moveClock(60_000);
  expect(await recorded(web)).toEqual([...listed, "policy violations counted count=1"]);
  const log = await web.log();
  for (const sent of ["kept", "anywhere", "nowhere"]) {
    expect(log).not.toContain(sent);
  }
});
