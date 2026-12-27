// The keys that a part of the page has for itself: each alone, and no other.
import { expect, test } from "bun:test";
import { hearsPlain } from "../src/plain-keys";

/** An element with a key of its own, `Enter`, and what became of the last press on it. */
function element() {
  const host = new EventTarget();
  const aborted = new AbortController();
  let ran = 0;
  hearsPlain(host as HTMLElement, { Enter: () => (ran += 1) }, aborted.signal);
  return {
    aborted,
    /** Presses `Enter`, with `rest` in place of what a plain press has: how often it ran, and whether the browser is to do nothing more. */
    presses(rest: object = {}) {
      ran = 0;
      const event = new Event("keydown", { cancelable: true });
      const plain = { key: "Enter", keyCode: 13, isComposing: false, ctrlKey: false, altKey: false, metaKey: false, shiftKey: false };
      host.dispatchEvent(Object.assign(event, plain, rest));
      return [ran, event.defaultPrevented];
    },
  };
}

test("a key of its own runs, and is used up by that", () => {
  const { presses } = element();
  expect([presses(), presses()]).toEqual([[1, true], [1, true]]);
});

test("another key, one with a modifier and one that an input method takes are left alone", () => {
  const { presses } = element();
  for (const rest of [{ key: "x" }, { ctrlKey: true }, { altKey: true }, { metaKey: true }, { shiftKey: true }, { isComposing: true }]) {
    expect(presses(rest), JSON.stringify(rest)).toEqual([0, false]);
  }
});

test("it hears nothing more once it is told to stop", () => {
  const { aborted, presses } = element();
  aborted.abort();
  expect(presses()).toEqual([0, false]);
});
