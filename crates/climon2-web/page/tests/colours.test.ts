// The letter of a circle is black or white, whichever contrasts better with
// it (the status table of the web monitor acceptance documents). The
// contrasts here were worked out by the test, with the formula of WCAG 2.2.
import { expect, test } from "bun:test";
import { circle } from "../src/colours";

/** The sixteen session colours by their tokens. */
const TOKENS = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"].flatMap(
  (token) => [token, `bright-${token}`],
);

/** The contrast of two colours, each as red, green and blue from 0 to 255. */
function contrast(one: number[], other: number[]): number {
  const light = (colour: number[]) =>
    colour
      .map((part) => part / 255)
      .map((part) => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4))
      .reduce((sum, part, at) => sum + part * [0.2126, 0.7152, 0.0722][at], 0.05);
  return Math.max(light(one) / light(other), light(other) / light(one));
}

test("each session colour is a circle of its own, with the letter that reads better", () => {
  const fills = new Set<string>();
  for (const colour of TOKENS) {
    const { fill, letter } = circle(colour);
    const parts = (/^#(..)(..)(..)$/.exec(fill) as RegExpExecArray)
      .slice(1)
      .map((part) => Number.parseInt(part, 16));
    const better = contrast(parts, [0, 0, 0]) > contrast(parts, [255, 255, 255]);
    expect(letter as string, colour).toBe(better ? "black" : "white");
    fills.add(fill);
  }
  expect(fills.size).toBe(16);
  expect([circle("black").letter, circle("bright-white").letter]).toEqual(["white", "black"]);
});

test("a session without a colour is bright black", () => {
  expect(circle(null)).toEqual({ fill: "#5c6370", letter: "white" });
  expect(circle("bright-black")).toEqual(circle(null));
});
