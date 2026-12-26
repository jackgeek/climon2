// How a dim text of a session is made to stand out from what is behind it,
// for a user who asked for minimum contrast (WACC-07 of the web monitor
// acceptance documents; resolution #1141, item 30). xterm.js does that for
// every other text, but has a dim one reach half of it, so that it stays
// dimmer than the rest. The contrast of two colours is that of WCAG 2.2.
// Nothing here draws.

/** The least contrast of a session's text with minimum contrast on. */
export const LEAST = 4.5;

/** Red, green and blue from 0 to 255, and how much of it covers what is behind, from 0 to 1. */
type Colour = [number, number, number, number];

/** What is behind a cell that has no colour of its own there: the terminal's ground. */
const GROUND: Colour = [20, 22, 27, 1];
/** The colours that a text goes towards. One of them reaches the least contrast on every ground. */
const ENDS: Colour[] = [
  [255, 255, 255, 1],
  [0, 0, 0, 1],
];
/** In how many steps it goes there. */
const STEPS = 20;

/** The colour that a computed style writes as `rgb(1, 2, 3)` or `rgba(1, 2, 3, 0.5)`. */
function read(style: string): Colour {
  const [red, green, blue, alpha = 1] = style.slice(style.indexOf("(") + 1, -1).split(",").map(Number);
  return [red, green, blue, alpha];
}

/** `share` of `one` over `other`. */
function mixed(one: Colour, other: Colour, share: number): Colour {
  const part = (at: 0 | 1 | 2) => Math.round(one[at] * share + other[at] * (1 - share));
  return [part(0), part(1), part(2), 1];
}

function light([red, green, blue]: Colour): number {
  // WCAG parts the two at 0.04045 of 255, which lies between 10 and 11.
  const part = (value: number) => (value <= 10 ? value / 255 / 12.92 : ((value / 255 + 0.055) / 1.055) ** 2.4);
  return 0.2126 * part(red) + 0.7152 * part(green) + 0.0722 * part(blue) + 0.05;
}

/** The contrast of two colours that cover what is behind them, whose parts are whole numbers. */
export function contrast(one: Colour, other: Colour): number {
  return Math.max(light(one) / light(other), light(other) / light(one));
}

/** Whether a text with the contrast `ratio` stands out enough. */
export function enough(ratio: number): boolean {
  return ratio >= LEAST;
}

/**
 * The colour of a text whose computed style has it as `ink` on `ground`, so
 * that it has the least contrast and is no brighter than it needs for that.
 * Empty for a text that has it already.
 */
export function lifted(ink: string, ground: string): string {
  const own = read(ground);
  const behind = mixed(own, GROUND, own[3]);
  const text = read(ink);
  const seen = mixed(text, behind, text[3]);
  if (enough(contrast(seen, behind))) {
    return "";
  }
  const [end] = [...ENDS].sort((one, other) => contrast(other, behind) - contrast(one, behind));
  const steps = Array.from({ length: STEPS }, (_, step) => mixed(end, seen, (step + 1) / STEPS));
  const [red, green, blue] = steps.find((step) => enough(contrast(step, behind))) as Colour;
  return `rgb(${red}, ${green}, ${blue})`;
}
