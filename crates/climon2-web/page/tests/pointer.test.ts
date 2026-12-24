// WTERM-05 of the web monitor acceptance documents: Shift and a drag select
// while a program has the mouse. That xterm.js then selects, and tells the
// program nothing, is the Page layer's (crates/climon2-e2e/browser).
import { expect, test } from "bun:test";
import { type Pointed, presses } from "../src/pointer";

/** What xterm.js reads of a press that was given with these keys held. */
function given(platform: string, tracking: Pointed["modes"]["mouseTrackingMode"], held: object) {
  const press = { shiftKey: false, altKey: false, ...held } as MouseEvent;
  const options = { macOptionClickForcesSelection: true };
  presses(press, { modes: { mouseTrackingMode: tracking }, options }, platform);
  return [options.macOptionClickForcesSelection, press.altKey];
}

test("on a Mac a press with Shift is one that selects, while a program has the mouse", () => {
  for (const tracking of ["x10", "vt200", "drag", "any"] as const) {
    expect(given("MacIntel", tracking, { shiftKey: true })).toEqual([true, true]);
  }
});

test("every other press is left as it is, and Option by itself selects nothing", () => {
  expect(given("MacIntel", "none", { shiftKey: true })).toEqual([false, false]);
  expect(given("MacIntel", "any", {})).toEqual([false, false]);
  expect(given("MacIntel", "any", { altKey: true })).toEqual([false, true]);
  for (const platform of ["Linux x86_64", "Win32", "iPhone", "not a Mac"]) {
    expect(given(platform, "any", { shiftKey: true })).toEqual([false, false]);
  }
});
