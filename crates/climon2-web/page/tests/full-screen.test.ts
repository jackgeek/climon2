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

function drawn(browser = new Browser()) {
  const buttons = [new Button(), new Button()];
  const heard = new AbortController();
  fullScreen(browser as unknown as Document, buttons as unknown as HTMLElement[], heard.signal);
  const states = () => buttons.map(({ hidden, pressed }) => [hidden, pressed]);
  return { browser, buttons, heard, states };
}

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
