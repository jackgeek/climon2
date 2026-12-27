// The keys of the commands (#1391): WKEY-01 and the default keys of WKEY-02
// at the Page layer. The table is the monitor library's own, as its case file
// has it (`BINDINGS`). A page that is given its session directly shows what
// each key does and what is typed; the last test has a real web monitor and
// real sessions.
import type { Page } from "@playwright/test";
import { keepsWrites } from "../clipboard";
import { shows } from "../drawn";
import { BINDINGS, row, sessions, tell } from "../fed";
import { COLUMNS, ROWS, given, input } from "../given";
import { type Clocks, expect, test } from "../harness";
import { Program } from "../program";
import { shown } from "../shown";
import { TOGGLE, freezes, picture } from "../snapshot-mode";
import type { WebMonitor } from "../web-monitor";

declare global {
  /** The keys that were pressed, as the browser has them once the page is done. */
  var pressed: KeyboardEvent[];
}

/** The library's prefix, and what a terminal sends for it. */
const PREFIX = "Control+5";
const SENT = "\x1d";

/** Shows the middle one of three sessions, with the keyboard in it, and keeps every key press. */
async function opened(page: Page, web: WebMonitor, clocks: Clocks): Promise<void> {
  // Copy session clipboard begins a write of the clipboard, which is kept in the page.
  await keepsWrites(page);
  await given(page, web, "ready");
  // The session takes keys once it is drawn.
  await shows(page, clocks, "ready");
  await tell(page, [sessions(["0", "1", "2"].map((session) => row(session)))]);
  await page.locator("#terminal textarea").focus();
  await page.evaluate(() => {
    globalThis.pressed = [];
    addEventListener("keydown", (event) => pressed.push(event), { capture: true });
  });
}

/** Tells the page that the session `1` stands so. */
function stands(page: Page, view: string, control: string, message: string | null = null): Promise<void> {
  return tell(page, [{ type: "selection", session: "1", view, control, message, older_omitted: false }]);
}

/** A key of the library's table, as Playwright presses it. */
function named(key: string): string {
  return key
    .replace("Ctrl+", "Control+")
    .replace(/(Up|Down)$/, "Arrow$1")
    .replace(/[A-Z]$/, (letter) => letter.toLowerCase());
}

/** Whether the page kept the browser from its own action for every key since the last look but the modifiers. */
function kept(page: Page): Promise<boolean> {
  return page.evaluate(() => {
    const keys = pressed.splice(0).filter(({ key }) => !["Control", "Alt", "Shift"].includes(key));
    return keys.length > 0 && keys.every((event) => event.defaultPrevented);
  });
}

/** The requests of `type` that the page made. */
function requests(page: Page, type: string): Promise<Record<string, unknown>[]> {
  return page.evaluate(
    (type) =>
      sent
        .filter((one) => one.startsWith("{"))
        .map((one) => JSON.parse(one))
        .filter((message) => message.type === type),
    type,
  );
}

/** Whether the sidebar has the keyboard, or the session. */
async function keyboard(page: Page, place: "#sidebar" | "#terminal"): Promise<void> {
  await expect(page.locator(`${place} :focus`)).toHaveCount(1);
}

/** Has the clipboard hold `text`, cut from a field of the test's own, and gives the session the keyboard back. */
async function cuts(page: Page, text: string): Promise<void> {
  await page.evaluate(() => {
    const scratch = document.createElement("textarea");
    scratch.id = "scratch";
    // It takes no room from the terminal, which keeps its size.
    scratch.style.position = "fixed";
    document.body.append(scratch);
  });
  const scratch = page.locator("#scratch");
  await scratch.fill(text);
  await scratch.press("ControlOrMeta+a");
  await scratch.press("ControlOrMeta+x");
  await expect(scratch).toHaveValue("");
  await scratch.evaluate((scratch) => scratch.remove());
  await page.locator("#terminal textarea").focus();
}

/** What each built command does, and then the way back. Every other command with a key cannot run here: its key is its own all the same, and leaves the keyboard with the session. */
function does(page: Page, press: (id: string) => Promise<void>): Record<string, () => Promise<void>> {
  const chosen = async (session: string) => {
    const [last] = (await requests(page, "session_select")).slice(-1);
    expect(last).toMatchObject({ session });
    await stands(page, "live", "controlling");
  };
  const crossed = async () => {
    await keyboard(page, "#sidebar");
    await press("focus.previous");
    await keyboard(page, "#terminal");
  };
  /** The annotations drawer opens on the selected session, with the keyboard in `field`. */
  const annotates = (field: string) => async () => {
    await expect(page.locator(field)).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(page.locator("#annotations-drawer")).toBeHidden();
    await keyboard(page, "#terminal");
  };
  return {
    "session.annotations": annotates("#annotations-name"),
    "session.rename": annotates("#annotations-name"),
    "session.note": annotates("#annotations-note"),
    "session.colour": annotates("#annotations-colour"),
    "sessions.focus": crossed,
    "focus.next": crossed,
    "focus.previous": crossed,
    "sessions.large": async () => {
      await expect(page.locator("#close-list")).toBeVisible();
      await page.keyboard.press("Escape");
      await keyboard(page, "#terminal");
    },
    palette: async () => {
      await expect(page.getByRole("combobox", { name: "Type a command" })).toBeFocused();
      await page.keyboard.press("Escape");
      await keyboard(page, "#terminal");
    },
    "keys.list": async () => {
      await expect(page.getByRole("combobox", { name: "Search commands" })).toBeFocused();
      await page.keyboard.press("Escape");
      await keyboard(page, "#terminal");
    },
    "clipboard.copy": async () => {
      const [last] = (await requests(page, "clipboard_pull")).slice(-1);
      expect(last).toMatchObject({ session: "1" });
      await keyboard(page, "#terminal");
    },
    "links.open": async () => {
      await expect(page.locator("#links-panel")).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(page.locator("#links-panel")).toBeHidden();
      await keyboard(page, "#terminal");
    },
    "sessions.next": () => chosen("2"),
    "sessions.previous": () => chosen("0"),
    "drawers.toggle": async () => {
      await expect(page.locator("#sidebar")).toBeHidden();
      await press("drawers.toggle");
      await expect(page.locator("#sidebar")).toBeVisible();
    },
    "session.delete": async () => {
      await expect(page.getByRole("button", { name: "Cancel" })).toBeVisible();
      await page.keyboard.press("Escape");
      await keyboard(page, "#terminal");
    },
  };
}

for (const mode of ["direct", "prefixed"]) {
  test(`WKEY-02: each default key runs its command in the ${mode} mode, and the browser does nothing @all`, async ({ page, web, clocks }) => {
    await opened(page, web, clocks);
    await page.keyboard.press(PREFIX);
    await page.keyboard.press(mode === "direct" ? "1" : "2");
    await expect(page.locator("#header-items")).toContainText(mode === "direct" ? "Direct" : "Prefixed");
    const presses = async (key: string) => {
      if (mode === "prefixed" || !/^(Ctrl|Alt)\+/.test(key)) {
        await page.keyboard.press(PREFIX);
      }
      await page.keyboard.press(named(key));
    };
    const defaults = BINDINGS.commands.filter(
      ({ id, scope, keys }) => scope === "everywhere" && keys.length > 0 && !id.startsWith("mode."),
    );
    // Those of docs/for-humans/behaviour/monitor/keys.md, less the two that change the mode.
    expect(defaults).toHaveLength(18);
    const keysOf = (id: string) => defaults.find((command) => command.id === id)?.keys ?? [];
    const effects = does(page, (id) => presses(keysOf(id)[0].key));
    for (const { id, keys } of defaults) {
      for (const { key } of keys) {
        await test.step(`${id} by ${key}`, async () => {
          await kept(page);
          await presses(key);
          expect(await kept(page)).toBe(true);
          await (effects[id]?.() ?? keyboard(page, "#terminal"));
        });
      }
    }
    // Not one of them was typed.
    expect(await input(page)).toEqual([]);
    await page.keyboard.press("a");
    await expect.poll(() => input(page)).toEqual(["input a"]);
  });
}

test("WKEY-02: the take-control key acts on its screen alone @all", async ({ page, web, clocks }) => {
  await opened(page, web, clocks);
  await page.keyboard.press("t");
  await expect.poll(() => input(page)).toEqual(["input t"]);
  await stands(page, "placeholder", "not_controlling", "Elsewhere");
  await expect(page.locator("#take-control")).toBeVisible();
  await expect(page.locator("#take-control-button")).toBeEnabled();
  await kept(page);
  await page.keyboard.press("t");
  expect(await kept(page)).toBe(true);
  expect(await requests(page, "session_take_control")).toMatchObject([{ session: "1" }]);
  expect(await input(page)).toEqual(["input t"]);
});

test("WKEY-02: a text field keeps the keys that edit its text, and no command runs by them @all", async ({ page, web, clocks }) => {
  await opened(page, web, clocks);
  await page.getByRole("button", { name: "Compose" }).click();
  const text = page.locator("#compose-text");
  await expect(text).toBeFocused();
  // Undo, redo, select all and cut, each by the browser's own action. `Ctrl+Y` is a command's too.
  await page.keyboard.type("one");
  await kept(page);
  await page.keyboard.press("Control+z");
  await expect(text).toHaveValue("");
  await page.keyboard.press("Control+y");
  expect(await kept(page)).toBe(false);
  await expect(text).toHaveValue("one");
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Control+x");
  await expect(text).toHaveValue("");
  await page.keyboard.press("Control+v");
  await expect(text).toHaveValue("one");
  // Any other key of a command is used up as before.
  await kept(page);
  await page.keyboard.press("Control+s");
  expect(await kept(page)).toBe(true);
  await expect(text).toBeFocused();
  // After a prefix it is no key of the field.
  await page.keyboard.press(PREFIX);
  await page.keyboard.press("Control+x");
  expect(await kept(page)).toBe(true);
  await expect(text).toHaveValue("one");
  // In the session it is the command's.
  await page.keyboard.press("Escape");
  await keyboard(page, "#terminal");
  await page.keyboard.press("Control+y");
  expect(await kept(page)).toBe(true);
  expect(await input(page)).toEqual([]);
  expect(await requests(page, "clipboard_pull")).toMatchObject([{ session: "1" }]);
});

test("WKEY-01: a prefix waits for the key after it, and a key is a command's or the session's @all", async ({ page, web, clocks }) => {
  await opened(page, web, clocks);
  const cue = page.locator("#prefix");
  const typed: string[] = [];
  const types = async (keys: string[], text: string) => {
    for (const key of keys) {
      await page.keyboard.press(key);
    }
    typed.push(text);
    await expect.poll(async () => (await input(page)).join("").replaceAll("input ", "")).toBe(typed.join(""));
    await expect(cue).toBeHidden();
  };
  await page.keyboard.press(PREFIX);
  await expect(cue).toHaveText("Direct · prefix…");
  await types(["Control+s"], "\x13");
  await types([PREFIX, PREFIX], SENT);
  await types([PREFIX, "q"], `${SENT}q`);

  // A paste completes no command.
  await cuts(page, "x");
  await page.keyboard.press(PREFIX);
  await expect(cue).toBeVisible();
  await types(["Control+v"], SENT);
  await expect.poll(async () => (await requests(page, "part")).map(({ text }) => text)).toEqual(["x"]);

  // A prefix that waited is gone with what it was for: then `x` is no command's key.
  await page.keyboard.press(PREFIX);
  await expect(cue).toBeVisible();
  await stands(page, "placeholder", "not_controlling", "Elsewhere");
  await expect(cue).toBeHidden();
  await stands(page, "live", "controlling");
  await tell(page, [{ type: "show", restoration: 2, session: "1", columns: COLUMNS, rows: ROWS }]);
  await page.evaluate(() => gives("again"));
  await shows(page, clocks, "again");
  await page.locator("#terminal textarea").focus();
  await types(["x"], "x");

  // In the Prefixed mode a lone key of a command is the session's.
  await page.keyboard.press(PREFIX);
  await page.keyboard.press("2");
  await expect(page.locator("#header-items")).toContainText("Prefixed");
  await types(["Control+s"], "\x13");
  await keyboard(page, "#terminal");
});

/** What the session was given, in order: input, and `break` with the number of its `show`. */
function drove(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    sent.flatMap((one) => {
      const { type, restoration } = one.startsWith("{") ? JSON.parse(one) : { type: "input", restoration: 0 };
      return type === "input" ? [one] : type === "break" ? [`break ${restoration}`] : [];
    }),
  );
}

/** Presses Ctrl and the key that a browser calls `key`, as Windows, Linux and macOS have it, and holds it when it is `repeat`ed. */
function breaks(page: Page, key = "Cancel", repeat = false): Promise<void> {
  return page.evaluate(
    ({ key, repeat }) => {
      const press = { key, repeat, ctrlKey: true, bubbles: true, cancelable: true };
      (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", press));
    },
    { key, repeat },
  );
}

test("WMSG-03: Ctrl+Break is given to the session once, between the keys around it, in both key modes @all", async ({ page, web, clocks }) => {
  await opened(page, web, clocks);
  const cue = page.locator("#prefix");
  await page.keyboard.press("a");
  // By the browser's own press, held down, and by each name of the key.
  await page.keyboard.down("Control");
  await page.keyboard.down("Pause");
  await page.keyboard.down("Pause");
  await page.keyboard.up("Pause");
  await page.keyboard.up("Control");
  expect(await kept(page)).toBe(true);
  await page.keyboard.press("b");
  const given = ["input a", "break 1", "input b"];
  expect(await drove(page)).toEqual(given);
  for (const key of ["Cancel", "Attn"]) {
    await breaks(page, key);
    await breaks(page, key, true);
    given.push("break 1");
    expect(await drove(page)).toEqual(given);
  }
  // Pause alone is no Ctrl+Break.
  await page.keyboard.press("Pause");
  expect(await drove(page)).toEqual(given);

  // A prefix waits on for the key after it.
  await page.keyboard.press(PREFIX);
  await expect(cue).toBeVisible();
  await breaks(page);
  given.push("break 1");
  expect(await drove(page)).toEqual(given);
  await expect(cue).toBeVisible();
  await page.keyboard.press("2");
  await expect(page.locator("#header-items")).toContainText("Prefixed");
  await breaks(page);
  given.push("break 1");
  expect(await drove(page)).toEqual(given);
});

test("WMSG-03: Ctrl+Break goes nowhere but to a session that takes input, and not later @all", async ({ page, web, clocks }) => {
  await opened(page, web, clocks);
  const drops = async () => {
    await breaks(page);
    expect(await drove(page)).toEqual([]);
  };
  await test.step("the sidebar", async () => {
    await page.keyboard.press(PREFIX);
    await page.keyboard.press("Tab");
    await keyboard(page, "#sidebar");
    await drops();
    await page.keyboard.press("Escape");
    await keyboard(page, "#terminal");
  });
  await test.step("the command palette", async () => {
    await page.keyboard.press("Control+p");
    await expect(page.getByRole("combobox", { name: "Type a command" })).toBeFocused();
    await drops();
    await page.keyboard.press("Escape");
    await keyboard(page, "#terminal");
  });
  await test.step("the annotations drawer", async () => {
    await page.keyboard.press("Control+e");
    await expect(page.locator("#annotations-drawer")).toBeVisible();
    await drops();
    await page.keyboard.press("Escape");
    await keyboard(page, "#terminal");
  });
  await test.step("Snapshot mode, which goes on", async () => {
    await freezes(page);
    await drops();
    await expect(picture(page)).toBeVisible();
    await page.keyboard.press(TOGGLE);
    await expect(picture(page)).toBeHidden();
  });
  await test.step("a session controlled elsewhere", async () => {
    await stands(page, "placeholder", "not_controlling", "Elsewhere");
    await expect(page.locator("#take-control")).toBeVisible();
    await drops();
    await page.locator("#terminal textarea").focus();
    await drops();
  });
  // Taken again, it is given nothing of all that.
  await stands(page, "live", "controlling");
  await tell(page, [{ type: "show", restoration: 2, session: "1", columns: COLUMNS, rows: ROWS }]);
  await page.evaluate(() => gives("again"));
  await shows(page, clocks, "again");
  await page.locator("#terminal textarea").focus();
  expect(await drove(page)).toEqual([]);
  await breaks(page);
  expect(await drove(page)).toEqual(["break 2"]);
  // Nor is it given anything once the connection is lost.
  await page.evaluate(() => ends(1006));
  await expect(page.locator("#lost")).toBeVisible();
  await breaks(page);
  expect(await drove(page)).toEqual(["break 2"]);
});

test("WKEY-02: the keys change and leave a real session, which is typed none of them @all", async ({ page, web, clocks, used }) => {
  const other = await Program.start(web, "Other", used);
  await other.writes("other");
  const program = await shown(page, web, clocks, used);
  await keyboard(page, "#terminal");
  // From the terminal to the list of sessions and back.
  await page.keyboard.press(PREFIX);
  await page.keyboard.press("Tab");
  await keyboard(page, "#sidebar");
  await page.keyboard.press(PREFIX);
  await page.keyboard.press("Shift+Tab");
  await keyboard(page, "#terminal");
  await page.keyboard.type("a");
  await program.gets("a");
  // Of two sessions one of the two keys leads to the other, whichever is first.
  const order = await page.locator("#sessions button[data-session]").evaluateAll((rows) => rows.map((row) => row.textContent));
  const down = (order[0] as string).includes("Fixture");
  await page.keyboard.press(down ? "Alt+ArrowDown" : "Alt+ArrowUp");
  await shows(page, clocks, "other");
  await page.keyboard.type("b");
  await other.gets("b");
  await page.keyboard.press(PREFIX);
  await page.keyboard.press(down ? "ArrowUp" : "ArrowDown");
  await shows(page, clocks, "ready");
  await page.keyboard.type("c");
  await program.gets("ac");
  await other.gets("b");
});
