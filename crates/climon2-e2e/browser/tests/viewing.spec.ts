// WSEL-02 and WSEL-07 at the Page layer (#1371): what of the page keeps its
// session from being viewed, what its user does to acknowledge the attention
// a session asks for, and what takes no session. The web monitor and its
// sessions are real, and the program of the session says itself what it was
// told of the focus. Every expectation is written from the acceptance rows
// and from resolutions #239 (items 10 and 12) and #1137. That the web
// monitor holds every web view to the same is held at the Web layer
// (`tests/web_viewing.rs`).
import type { Page } from "@playwright/test";
import { choose, drawing, shows } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { type Clocks, expect, test } from "../harness";
import { pastes } from "../input-method";
import { signedIn } from "../pairing";
import { PANELS, SETTINGS } from "../panels";
import { PHONE } from "../phone";
import { Program } from "../program";
import { resizeWindow, settles } from "../room";
import { wheel } from "../scrolling";
import { shown } from "../shown";
import { toastGoes } from "../toast";

/** What a terminal tells a program that asked to be told of the focus. */
const [FOCUSED, UNFOCUSED] = ["\x1b[I", "\x1b[O"];

/** The session of `program` in `page`, which shows it and has drawn it. */
class Viewed {
  /** All that the program was sent. */
  private got = "";
  private times = 0;

  private constructor(
    private readonly page: Page,
    private readonly clocks: Clocks,
    private readonly program: Program,
    private readonly frames: Frames,
  ) {}

  /** Has the program ask to be told of the focus, and waits until it has it. */
  static async of(page: Page, clocks: Clocks, program: Program, frames: Frames): Promise<Viewed> {
    const viewed = new Viewed(page, clocks, program, frames);
    await program.writes("\x1b[?1004h asked");
    await shows(page, clocks, "asked");
    await viewed.follows();
    return viewed;
  }

  /** Waits until the program was told last that it has the focus, however often it was told of it since. */
  private async follows(): Promise<void> {
    await expect.poll(() => this.program.got()).toMatch(/^(\x1b\[[IO])*\x1b\[I$/);
    this.got = await this.program.got();
  }

  /** The program was sent `more` since it was last looked at, and nothing else. */
  async gets(more: string): Promise<void> {
    this.got += more;
    await this.program.gets(this.got);
  }

  /** The program asks for attention, and the page hears of it. Whether that is news, which has a toast: attention that nobody acknowledged goes on. */
  async raises(): Promise<boolean> {
    const news = this.frames.states[this.program.session] !== "needs_attention";
    // Another state than the last, as one that is reported again is no news.
    this.times += 1;
    const state = this.times % 2 ? "idle" : "done";
    this.frames.toasted = undefined;
    await this.program.writes(`\x1b]7501;state=${state}\x1b\\`);
    await this.stands("needs_attention");
    return news;
  }

  /** The session's status is `state`, now and once its program has written once more. */
  async stands(state: string): Promise<void> {
    const { frames, page, clocks, program } = this;
    await expect.poll(() => frames.states[program.session]).toBe(state);
    this.times += 2;
    const mark = `=${this.times}=`;
    await program.writes(`\r\n${mark}`);
    await drawing(clocks, `${mark} to come`, async () => frames.drew(mark) || undefined);
    expect(frames.states[program.session]).toBe(state);
    await expect(page.locator("#take-control")).toBeHidden();
  }

  /** What the page did with the toast of what was just raised. */
  async toasted(): Promise<string | undefined> {
    await expect.poll(() => this.frames.toasted).toBeDefined();
    return this.frames.toasted;
  }

  /** The toast that shows is dismissed, which acknowledges nothing. */
  async dismisses(): Promise<void> {
    const { page, frames, program } = this;
    const before = frames.states[program.session];
    await expect(page.locator("#toast")).toBeVisible();
    const text = await page.locator("#toast-rest").textContent();
    await page.locator("#toast-dismiss").click();
    await expect(page.locator("#toast-rest")).not.toHaveText(text as string);
    expect(frames.states[program.session]).toBe(before);
  }

  /** What `leaves` does keeps the session from being viewed, and it is viewed again after `comes`, which `acknowledges` its attention or not. */
  async without(leaves: () => Promise<unknown>, comes: () => Promise<unknown>, acknowledges: boolean): Promise<void> {
    await leaves();
    await this.gets(UNFOCUSED);
    const news = await this.raises();
    // The attention has a toast, which would be in the way of the session too.
    // A page that cannot be seen shows it once it can, and one whose controls
    // leave it no room once they do.
    const shown = news && this.frames.visible && (await this.toasted()) === "toast_shown";
    if (shown) {
      await this.dismisses();
    }
    const before = this.frames.requests.length;
    await comes();
    const late = news && !shown;
    if (late) {
      await this.dismisses();
    } else {
      await this.gets(FOCUSED);
    }
    await this.stands(acknowledges ? "acknowledged" : "needs_attention");
    if (late) {
      // The web monitor heard that the page has room for the toast before it had the page show it, so the session may have been viewed for a moment.
      await this.follows();
    }
    const sent = acknowledges ? ["session_acknowledge"] : [];
    expect(this.frames.requests.slice(before)).toEqual(sent);
  }

  /** The sidebar has the keyboard, and the command that opened it shrinks it, which acknowledges. */
  async shrinksTheSidebar(): Promise<void> {
    const { page, clocks, frames } = this;
    await page.keyboard.press("Control+s");
    await this.gets(UNFOCUSED);
    await this.raises();
    await this.dismisses();
    const [requests, pictures] = [frames.requests.length, frames.shows.length];
    await page.keyboard.press("Control+s");
    await expect(page.locator("#sidebar")).toHaveClass(/collapsed/);
    await settles(page, clocks);
    await expect.poll(() => frames.shows.length).toBe(pictures + 1);
    await this.stands("acknowledged");
    await this.follows();
    expect(frames.requests.slice(requests)).toEqual(["session_acknowledge"]);
  }
}

/** Has `page` find itself hidden, or in a window without the focus, and has the browser say so. `undefined` ends it. */
function finds(page: Page, not: "visible" | "focused" | undefined): Promise<void> {
  return page.evaluate((not) => {
    const away = not !== undefined;
    const own = (name: string, value: unknown) => {
      Reflect.deleteProperty(document, name);
      if (away) {
        Object.defineProperty(document, name, { configurable: true, value });
      }
    };
    own("hasFocus", () => false);
    own("visibilityState", not === "visible" ? "hidden" : "visible");
    document.dispatchEvent(new Event("visibilitychange"));
    window.dispatchEvent(new Event(away ? "blur" : "focus"));
  }, not);
}

test("WSEL-07: a panel, the sidebar, a hidden tab, scrolling back and a notice each keep the session from being viewed, and only a return from the sessions acknowledges: wide @all", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  const viewed = await Viewed.of(page, clocks, program, frames);
  const press = (key: string) => () => page.keyboard.press(key);

  for (const { name } of SETTINGS) {
    await test.step(name, async () => {
      const opens = async () => {
        await page.locator("#settings").click();
        await page.getByRole("tab", { name, exact: true }).click();
      };
      await viewed.without(opens, press("Escape"), false);
    });
  }
  await test.step("the sessions list", async () => {
    await viewed.without(press("Control+g"), press("Escape"), true);
    await viewed.without(press("Control+g"), () => page.locator("#close-list").click(), true);
  });
  await test.step("the sidebar", async () => {
    const browses = async () => {
      await page.keyboard.press("Control+s");
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("ArrowUp");
    };
    await viewed.without(browses, press("Escape"), true);
    // A press on the session brings the keyboard back. The program, which has the mouse, hears nothing of it.
    await program.writes("\x1b[?1000h\x1b[?1006h");
    await viewed.without(browses, () => page.mouse.click(900, 400), true);
    await program.writes("\x1b[?1000l\x1b[?1006l");
    // Shrinking the sidebar gives the session another size, which is drawn before it is viewed.
    await viewed.shrinksTheSidebar();
  });
  for (const not of ["visible", "focused"] as const) {
    await test.step(`not ${not}`, async () => {
      await viewed.without(() => finds(page, not), () => finds(page, undefined), false);
    });
  }
  await test.step("scrolled back", async () => {
    await program.writes(Array.from({ length: 100 }, (_, at) => `\r\nline ${at}`).join(""));
    await shows(page, clocks, "line 99");
    // xterm.js moves the rows with the page's frames.
    const scrolled = (back: boolean) =>
      drawing(clocks, "the page to scroll", async () => frames.scrolled === back || undefined);
    const scrollsBack = async () => {
      await wheel(page, -400);
      await scrolled(true);
    };
    const returns = async () => {
      await page.getByRole("button", { name: "↓ Live" }).click();
      await scrolled(false);
    };
    await viewed.without(scrollsBack, returns, false);
  });
  await test.step("a notice over the cells", async () => {
    const said = page.locator("#said");
    const pastesTooMuch = async () => {
      await pastes(page, "a".repeat(1_048_577));
      await expect(said).toBeVisible();
    };
    const waits = async () => {
      await clocks.advance(3000);
      await expect(said).toBeHidden();
    };
    await viewed.without(pastesTooMuch, waits, false);
  });
  await test.step("a toast over the cells", async () => {
    const other = await Program.start(web, "Quartz", used);
    const raises = async () => {
      await other.writes("\x1b]7501;state=idle\x1b\\");
      await expect(page.locator("#toast-rest")).toHaveText("Quartz");
    };
    const waits = async () => {
      await expect(page.locator("#toast-rest")).toHaveText("Quartz");
      await toastGoes(clocks, [page]);
    };
    await viewed.without(raises, waits, false);
  });
});

test("WSEL-07: each tab of the sheet keeps the session from being viewed, and only a return from the sessions acknowledges: phone @all", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await settles(page, clocks);
  await expect.poll(() => frames.shows.length).toBe(2);
  const viewed = await Viewed.of(page, clocks, program, frames);
  for (const { name, title } of PANELS) {
    if (title === undefined) {
      await test.step(name, async () => {
        const opens = async () => {
          await page.locator("#strip-sessions").click();
          await page.getByRole("tab", { name, exact: true }).click();
        };
        await viewed.without(opens, () => page.keyboard.press("Escape"), name === "Sessions");
      });
    }
  }
});

test("WSEL-02 and WSEL-07: on the take control screen nothing but its button takes the session or acknowledges it @all", async ({ page, context, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  // The program asks for attention while a panel covers the session. The other page's choice acknowledges that, and nothing that is asked for afterwards.
  const viewed = await Viewed.of(page, clocks, program, frames);
  await page.keyboard.press("Control+g");
  await viewed.gets(UNFOCUSED);
  await viewed.raises();
  const other = await context.newPage();
  const theirs = new Frames(other);
  await other.goto(web.address);
  await signedIn(other);
  await choose(other, "Fixture");
  await shows(other, clocks, "asked");
  const screen = page.locator("#take-control");
  const loses = (there: boolean) =>
    drawing(clocks, "the take control screen", async () => (await screen.isVisible()) === there || undefined);
  await loses(true);
  const states = () => [frames.states[program.session], theirs.states[program.session]];
  await expect.poll(states).toEqual(["acknowledged", "acknowledged"]);
  await program.writes("\x1b]7501;state=done\x1b\\");
  await expect.poll(states).toEqual(["needs_attention", "needs_attention"]);

  await page.bringToFront();
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  // The other page views the session, so that the toast is for this one alone, where it would be in the way.
  await page.locator("#toast-dismiss").click();
  await expect(page.locator("#toast")).toBeHidden();
  const [requests, pictures, typed] = [frames.requests.length, theirs.shows.length, frames.typed.length];
  // The window gets the focus again. A page that was hidden is another thing (WSEL-03, resume.spec.ts).
  await finds(page, "focused");
  await finds(page, undefined);
  // It browses the rows of the list and of the sidebar, and goes back from each.
  for (const key of ["Control+g", "Control+s"]) {
    for (const pressed of [key, "ArrowDown", "ArrowUp", "Escape"]) {
      await page.keyboard.press(pressed);
    }
  }
  await page.locator("#settings").click();
  await page.keyboard.press("Escape");
  await page.locator("#take-control-says").click();
  await page.keyboard.type("LOST");
  expect(frames.requests.slice(requests)).toEqual([]);
  expect(frames.typed.length).toBe(typed);
  await other.bringToFront();
  await program.writes("still theirs");
  await shows(other, clocks, "still theirs");
  await expect(screen).toBeVisible();
  expect(theirs.shows.length).toBe(pictures);
  expect(states()).toEqual(["needs_attention", "needs_attention"]);
  expect(await program.got()).toMatch(/^(\x1b\[[IO])*$/);

  // The control: its button does, once the session is drawn.
  await page.bringToFront();
  await page.getByRole("button", { name: "Take control" }).click();
  await loses(false);
  await shows(page, clocks, "still theirs");
  await expect.poll(states).toEqual(["acknowledged", "acknowledged"]);
  expect(frames.requests.slice(requests)).toEqual(["session_take_control"]);
});

test("WSEL-02: a page whose session is deleted asks for nothing of the session it falls to @all", async ({ page, web }) => {
  const [alpha, beta] = ["alpha", "beta"].map((title, order) => row(title, { title, order }));
  const selection = { type: "selection", session: "beta", view: "live", control: "controlling", message: null, older_omitted: false };
  await fed(page, web, [PREFERENCES, sessions([alpha, beta]), selection]);
  await tell(page, [
    { type: "sessions", rows: [], gone: ["beta"], complete: true },
    { ...selection, session: "alpha", view: "placeholder", control: "not_controlling", message: "You don't have control of this session." },
  ]);
  await expect(page.locator("#take-control")).toBeVisible();
  await page.keyboard.type("LOST");
  await page.keyboard.press("Control+g");
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  for (const request of ["session_select", "session_take_control", "session_acknowledge"]) {
    expect(await asked(page, request)).toEqual([]);
  }
});
