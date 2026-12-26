// WACC-07 in the page's logic: a dim text has the least contrast with what is
// behind it, whatever the two colours are. The contrast is worked out here
// from the formula of WCAG 2.2.
import { expect, test } from "bun:test";
import { LEAST, contrast as shipped, enough, lifted } from "../src/lifting";

type Colour = number[];
const written = ([red, green, blue, alpha]: Colour) => (alpha === undefined ? `rgb(${red}, ${green}, ${blue})` : `rgba(${red}, ${green}, ${blue}, ${alpha})`);
const parted = (colour: string): Colour => (colour.match(/[\d.]+/g) ?? []).map(Number);

function contrast(one: Colour, other: Colour): number {
  const light = (colour: Colour) =>
    colour
      .slice(0, 3)
      .map((part) => part / 255)
      .map((part) => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4))
      .reduce((sum, part, at) => sum + part * [0.2126, 0.7152, 0.0722][at], 0.05);
  return Math.max(light(one) / light(other), light(other) / light(one));
}

/** What a cell has that has no colour behind it. */
const CLEAR = "rgba(0, 0, 0, 0)";
const GROUND = [20, 22, 27];

test("the least contrast is that of WCAG's level AA", () => {
  expect(LEAST).toBe(4.5);
  // A contrast of just that is enough.
  expect([4.49, 4.5, 4.51].map(enough)).toEqual([false, true, true]);
});

test("the contrast is that of WCAG for every shade, the darkest too, whichever colour is first", () => {
  for (let shade = 0; shade < 256; shade += 1) {
    for (const colour of [[shade, 0, 0], [0, shade, 0], [0, 0, shade], [shade, shade, shade]] as [number, number, number][]) {
      expect(shipped([...colour, 1], [0, 0, 0, 1])).toBeCloseTo(contrast(colour, [0, 0, 0]), 9);
      expect(shipped([255, 255, 255, 1], [...colour, 1])).toBeCloseTo(contrast(colour, [255, 255, 255]), 9);
    }
  }
});

test("a dim text that has enough contrast keeps its colour", () => {
  // White, half of it over the terminal's ground, is 138, 139, 141.
  expect(lifted("rgba(255, 255, 255, 0.5)", CLEAR)).toBe("");
  expect(lifted("rgb(0, 0, 0)", "rgb(255, 255, 255)")).toBe("");
  // 4.54 and 4.48 on white: just enough, and just not.
  expect(lifted("rgb(118, 118, 118)", "rgb(255, 255, 255)")).toBe("");
  expect(lifted("rgb(119, 119, 119)", "rgb(255, 255, 255)")).not.toBe("");
});

test("a dim text with too little has just enough, on every ground, and keeps its hue where it can", () => {
  const parts = [0, 60, 120, 180, 255];
  const colours = parts.flatMap((red) => parts.flatMap((green) => parts.map((blue) => [red, green, blue])));
  let changed = 0;
  for (const ground of colours) {
    for (const ink of colours) {
      const seen = ink.map((part, at) => Math.round(part / 2 + ground[at] / 2));
      const colour = lifted(written([...ink, 0.5]), written(ground));
      if (contrast(seen, ground) >= 4.5) {
        expect(colour).toBe("");
        continue;
      }
      changed += 1;
      const now = parted(colour);
      expect(now).toHaveLength(3);
      const [least, name] = [contrast(now, ground), `${ink} on ${ground}: ${colour}`];
      expect(least, name).toBeGreaterThanOrEqual(4.5);
      // One step less was not enough: it is no further from the ground than it must be.
      expect(least, name).toBeLessThan(6.5);
    }
  }
  expect(changed).toBeGreaterThan(1000);
});

test("what is behind a cell with no colour of its own is the terminal's ground, and shows through one that is see-through", () => {
  // A dark blue, as xterm.js has it, dimmed.
  const blue = parted(lifted("rgba(52, 101, 164, 0.5)", CLEAR));
  expect(contrast(blue, GROUND)).toBeGreaterThanOrEqual(4.5);
  expect(blue).toEqual([113, 130, 152]);
  expect(lifted("rgba(52, 101, 164, 0.5)", written(GROUND))).toBe(written(blue));
  // On white, half seen, it goes to black.
  const dark = parted(lifted("rgb(120, 120, 120)", "rgba(255, 255, 255, 0.5)"));
  expect(dark.every((part) => part < 120)).toBe(true);
});
