// The button for full screen (#1934), over a stand-in for the browser's
// document and for the buttons.
import { expect, test } from "bun:test";
import { fullScreen } from "../src/full-screen";

/** A button that keeps what is drawn on it. */
class Button extends EventTarget {
  hidden = true;
  pressed = "";
  setAttribute(name: string, value: string): void {
    expect(name).toBe("aria-pressed");
    this.pressed = value;
  }
}

/** A document in a browser that shows a page in full screen, unless it `refuses`. */
class Browser extends EventTarget {
  fullscreenEnabled = true;
  fullscreenElement: object | null = null;
  readonly asked: string[] = [];
  refuses = false;
  readonly documentElement = { requestFullscreen: () => this.goes("enter", this.documentElement) };
  exitFullscreen = () => this.goes("leave", null);

  private goes(what: string, to: object | null): Promise<void> {
    this.asked.push(what);
    if (this.refuses) {
      return Promise.reject(new TypeError("no"));
    }
    this.now(to);
    return Promise.resolve();
  }

  /** `element` fills the screen now, or nothing does. */
  now(element: object | null): void {
    this.fullscreenElement = element;
    this.dispatchEvent(new Event("fullscreenchange"));
  }
}

/** A keyboard whose lock the browser gives once `settles` is called, or refuses. */
class Keyboard {
  readonly asked: string[] = [];
  settles: (() => void)[] = [];
  refuses = false;
  lock = (keys: string[]) => {
    this.asked.push(`lock ${keys}`);
    return new Promise<void>((given, refused) => {
      this.settles.push(() => (this.refuses ? refused(new DOMException("no", "AbortError")) : given()));
    });
  };
  unlock = () => void this.asked.push("unlock");
}

function drawn(browser = new Browser(), keyboard?: Keyboard, touch = false) {
  const buttons = [new Button(), new Button()];
  const heard = new AbortController();
  const said: string[] = [];
  const unsaid: string[] = [];
  fullScreen(
    {
      document: browser as unknown as Document,
      keyboard,
      buttons: buttons as unknown as HTMLElement[],
      touch: () => touch,
      says: (text) => said.push(text),
      unsays: (texts) => unsaid.push(...texts),
    },
    heard.signal,
  );
  const states = () => buttons.map(({ hidden, pressed }) => [hidden, pressed]);
  return { browser, buttons, heard, states, said, unsaid };
}

/** Everything that was settled has been heard. */
const heardAll = () => new Promise<void>((done) => setImmediate(done));

const each = (pressed: string) => [
  [false, pressed],
  [false, pressed],
];

test("each button shows the whole page in full screen and leaves it again, and both say so", () => {
  const { browser, buttons, states } = drawn();
  expect(browser.asked).toEqual([]);
  expect(states()).toEqual(each("false"));
  for (const button of buttons) {
    button.dispatchEvent(new Event("click"));
    expect(browser.fullscreenElement).toBe(browser.documentElement);
    expect(states()).toEqual(each("true"));
    button.dispatchEvent(new Event("click"));
    expect(browser.fullscreenElement).toBeNull();
    expect(states()).toEqual(each("false"));
  }
  expect(browser.asked).toEqual(["enter", "leave", "enter", "leave"]);
});

test("the buttons follow the browser, and a view that is drawn in full screen says so", () => {
  const browser = new Browser();
  browser.now(browser.documentElement);
  const { states } = drawn(browser);
  expect(states()).toEqual(each("true"));
  browser.now(null);
  expect(states()).toEqual(each("false"));
  expect(browser.asked).toEqual([]);
});

test("a browser without full screen for a page has no button", () => {
  for (const enabled of [false, undefined]) {
    const browser = new Browser();
    Object.assign(browser, { fullscreenEnabled: enabled, fullscreenElement: undefined });
    expect(drawn(browser).states()).toEqual([
      [true, "false"],
      [true, "false"],
    ]);
  }
});

test("a browser that refuses changes nothing", async () => {
  const { browser, buttons, states } = drawn();
  browser.refuses = true;
  buttons[0].dispatchEvent(new Event("click"));
  // Bun fails a test that leaves a rejection unheard.
  await Promise.resolve();
  expect(browser.asked).toEqual(["enter"]);
  expect(states()).toEqual(each("false"));
});

test("a view that is closed hears nothing more", () => {
  const { browser, buttons, heard, states } = drawn();
  heard.abort();
  buttons[0].dispatchEvent(new Event("click"));
  browser.now(browser.documentElement);
  expect(browser.asked).toEqual([]);
  expect(states()).toEqual(each("false"));
});

test("#2211: without a keyboard lock the page says that Escape leaves, each time it fills the screen", async () => {
  const { browser, said } = drawn();
  await heardAll();
  expect(said).toEqual([]);
  browser.now(browser.documentElement);
  await heardAll();
  expect(said).toEqual(["Press Escape to leave full screen"]);
  browser.now(null);
  await heardAll();
  expect(said).toHaveLength(1);
  browser.now(browser.documentElement);
  await heardAll();
  expect(said).toHaveLength(2);
});

test("#2211: with a keyboard lock Escape is locked in full screen alone, and the page says how to leave once it is", async () => {
  const keyboard = new Keyboard();
  const { browser, said } = drawn(new Browser(), keyboard);
  expect(keyboard.asked).toEqual([]);
  browser.now(browser.documentElement);
  await heardAll();
  expect(keyboard.asked).toEqual(["lock Escape"]);
  // Until the browser has given it, neither way is certain.
  expect(said).toEqual([]);
  keyboard.settles[0]();
  await heardAll();
  expect(said).toEqual(["Hold Escape to leave full screen"]);
  browser.now(null);
  await heardAll();
  expect(keyboard.asked).toEqual(["lock Escape", "unlock"]);
  // It is left before the lock is there: nothing is said.
  browser.now(browser.documentElement);
  browser.now(null);
  keyboard.settles[1]();
  await heardAll();
  expect(said).toHaveLength(1);
});

test("#2211: a browser that refuses the lock leaves by Escape, and the page says so", async () => {
  const keyboard = new Keyboard();
  keyboard.refuses = true;
  const { browser, said } = drawn(new Browser(), keyboard);
  browser.now(browser.documentElement);
  keyboard.settles[0]();
  await heardAll();
  expect(said).toEqual(["Press Escape to leave full screen"]);
});

test("#2211: a touch device may have no Escape, so the page names its button", async () => {
  for (const keyboard of [undefined, new Keyboard()]) {
    const { browser, said } = drawn(new Browser(), keyboard, true);
    browser.now(browser.documentElement);
    keyboard?.settles[0]();
    await heardAll();
    expect(said).toEqual(["Press the Full screen button again to leave full screen"]);
  }
});

test("#2211: a view that is drawn in full screen has the lock without a word, and gives it back when it is closed", async () => {
  const [browser, keyboard] = [new Browser(), new Keyboard()];
  browser.now(browser.documentElement);
  const { said, heard } = drawn(browser, keyboard);
  expect(keyboard.asked).toEqual(["lock Escape"]);
  keyboard.settles[0]();
  await heardAll();
  expect(said).toEqual([]);
  heard.abort();
  expect(keyboard.asked).toEqual(["lock Escape", "unlock"]);
  // A lock that comes to a closed view is told to nobody.
  const other = drawn(new Browser(), new Keyboard());
  other.browser.now(other.browser.documentElement);
  other.heard.abort();
  await heardAll();
  expect(other.said).toEqual([]);
});

test("#2211: how to leave is not said any more once the page has left", () => {
  const { browser, unsaid } = drawn();
  browser.now(browser.documentElement);
  expect(unsaid).toEqual([]);
  browser.now(null);
  expect(unsaid).toEqual([
    "Press the Full screen button again to leave full screen",
    "Hold Escape to leave full screen",
    "Press Escape to leave full screen",
  ]);
});
