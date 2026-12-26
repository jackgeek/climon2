// The bell of a web view (WTOAST-04 of the web monitor acceptance documents;
// resolution #1137, "Toasts and the bell"), with a stand-in for the
// browser's sound that is let to be heard when the test says so.
import { expect, test } from "bun:test";
import { Bell, hears } from "../src/bell";

const REFUSED = "The browser blocked the bell. Click, tap or press a key here, and the next one sounds.";
const NONE = "This browser cannot sound the bell";

/** A bell in a page that has the focus, whose browser lets no sound be heard yet. */
function page() {
  const page = { focused: true, ready: false, able: true };
  const log: string[] = [];
  const bell = new Bell({
    sound() {
      log.push("made");
      if (!page.able) {
        return undefined;
      }
      return {
        get ready() {
          return page.ready;
        },
        wakes: () => void log.push("wakes"),
        plays: () => void log.push("sound"),
        close: () => void log.push("closed"),
      };
    },
    focused: () => page.focused,
    says: (text) => void log.push(text),
  });
  return { page, bell, took: () => log.splice(0) };
}

test("WTOAST-04: the bell is off until it is turned on, and holds nothing of the browser's while it is off", () => {
  const { page: around, bell, took } = page();
  bell.turns(false);
  bell.wakes();
  bell.rings();
  expect(took()).toEqual([]);
  bell.turns(true);
  expect(took()).toEqual(["made", "wakes"]);
  bell.turns(true);
  expect(took()).toEqual([]);
  around.ready = true;
  bell.rings();
  expect(took()).toEqual(["sound"]);
  bell.turns(false);
  expect(took()).toEqual(["closed"]);
  bell.wakes();
  bell.rings();
  expect(took()).toEqual([]);
  bell.turns(true);
  expect(took()).toEqual(["made"]);
});

test("WTOAST-04: it sounds in a page that has the focus alone, and nothing is made up later", () => {
  const { page: around, bell, took } = page();
  around.ready = true;
  bell.turns(true);
  around.focused = false;
  took();
  bell.rings();
  around.focused = true;
  bell.wakes();
  expect(took()).toEqual([]);
  bell.rings();
  expect(took()).toEqual(["sound"]);
});

test("WTOAST-04: a refusal is explained once, until the bell was heard, and the bell that was refused stays unheard", () => {
  const { page: around, bell, took } = page();
  bell.turns(true);
  took();
  around.focused = false;
  bell.rings();
  expect(took()).toEqual([]);
  around.focused = true;
  bell.rings();
  bell.rings();
  expect(took()).toEqual([REFUSED]);
  // The user acts, and the browser lets the page be heard.
  bell.wakes();
  expect(took()).toEqual(["wakes"]);
  around.ready = true;
  bell.wakes();
  expect(took()).toEqual([]);
  bell.rings();
  expect(took()).toEqual(["sound"]);
  // It takes that back, as a phone does for a call.
  around.ready = false;
  bell.rings();
  expect(took()).toEqual([REFUSED]);
  // Turned off and on, it explains itself anew.
  bell.turns(false);
  bell.turns(true);
  took();
  bell.rings();
  expect(took()).toEqual([REFUSED]);
});

test("WTOAST-04: a browser that has no sound for a page is said to have none", () => {
  const { page: around, bell, took } = page();
  around.able = false;
  bell.turns(true);
  expect(took()).toEqual(["made"]);
  bell.wakes();
  bell.rings();
  bell.rings();
  expect(took()).toEqual([NONE]);
  bell.close();
  expect(took()).toEqual([]);
});

test("WTOAST-04: each act of the user wakes the bell that is there by then, before anything on the page takes the act, until the page is closed", () => {
  const target = new EventTarget();
  const closed = new AbortController();
  const woken: string[] = [];
  let name = "first";
  // What is on the page takes the click first, unless the bell is told on its way there.
  target.addEventListener("click", () => woken.push("taken"));
  hears(target, () => ({ wakes: () => void woken.push(name) }), closed.signal);
  for (const way of ["mousedown", "pointerup", "touchend", "click", "keydown"]) {
    name = way;
    target.dispatchEvent(new Event(way));
  }
  expect(woken).toEqual(["mousedown", "pointerup", "touchend", "click", "taken", "keydown"]);
  target.dispatchEvent(new Event("pointermove"));
  closed.abort();
  target.dispatchEvent(new Event("click"));
  expect(woken).toEqual(["mousedown", "pointerup", "touchend", "click", "taken", "keydown", "taken"]);
});
