// The letter of a circle is black or white, whichever contrasts better with
// it (the status table of the web monitor acceptance documents). The
// contrasts here were worked out by the test, with the formula of WCAG 2.2.
import { expect, test } from "bun:test";
import { circle, edge, pill } from "../src/colours";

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

/** The parts of a colour that is written `#rrggbb`. */
function parted(colour: string): number[] {
  return (/^#(..)(..)(..)$/.exec(colour) as RegExpExecArray)
    .slice(1)
    .map((part) => Number.parseInt(part, 16));
}

test("each session colour is a circle of its own, with the letter that reads better", () => {
  const fills = new Set<string>();
  for (const colour of TOKENS) {
    const { fill, letter } = circle(colour);
    const parts = parted(fill);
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

/** The ground of a row, plain, selected and highlighted, as the stylesheet has them. */
const GROUNDS = ["#1c1f26", "#2a2f3a", "#194574"];

test("the edge of a session's row is its colour, and can be seen", () => {
  expect(edge(null)).toBe("");
  for (const colour of TOKENS) {
    for (const ground of GROUNDS) {
      expect(contrast(parted(edge(colour)), parted(ground)), colour).toBeGreaterThanOrEqual(3);
    }
  }
  // The header and the strip write the session's label in it.
  for (const colour of TOKENS) {
    expect(contrast(parted(edge(colour)), parted(GROUNDS[0])), colour).toBeGreaterThanOrEqual(4.5);
  }
  // A session's black and bright black are drawn as one light enough to be seen.
  expect(edge("black")).toBe("#969dab");
  expect(edge("bright-black")).toBe("#969dab");
  expect(edge("green")).toBe("#98c379");
});

/** The colour of each status, from the status table of the acceptance documents. */
const STATUSES = {
  yellow: ["needs_attention"],
  cyan: ["acknowledged"],
  green: ["running", "succeeded"],
  white: ["idle", "disconnected", "link_disconnected", "dialling", "pair_again"],
  red: ["failed_exit", "failed_signal", "unavailable", "link_lost", "terminating"],
  "bright-black": ["starting", "awaiting_resources", "on_hold", "relay_full", "removing"],
  magenta: ["upgrade"],
};

test("each status is a pill in its colour, and only two have a ground of their own", () => {
  const plain = pill("idle").ground;
  const inks = Object.entries(STATUSES).map(([colour, states]) => {
    const found = states.filter((state) => state !== "running").map((state) => pill(state).ink);
    expect(new Set(found).size, colour).toBe(1);
    return found[0];
  });
  expect(new Set(inks).size).toBe(inks.length);
  for (const state of Object.values(STATUSES).flat()) {
    const { ink, ground } = pill(state);
    expect(contrast(parted(ink), parted(ground)), state).toBeGreaterThanOrEqual(4.5);
    expect(ground === plain, state).toBe(!["needs_attention", "running"].includes(state));
  }
  // The solid one is light with dark text. The quiet one is dark with light text.
  const bright = (state: string) => contrast(parted(pill(state).ground), [0, 0, 0]);
  expect(bright("needs_attention")).toBeGreaterThan(5);
  expect(bright("running")).toBeLessThan(2);
  expect(plain).toBe(GROUNDS[0]);
});
