// The colours a session can have, as the page draws them (resolution #1139;
// the status table of the web monitor acceptance documents).

/** The circle of a session: its colour, and that of the letter in it. */
export type Circle = { fill: string; letter: "black" | "white" };

/**
 * The circle of each session colour, by its token. The letter is black or
 * white, whichever contrasts better: a test works that out for each.
 */
const CIRCLES: Record<string, Circle> = {
  black: { fill: "#000000", letter: "white" },
  red: { fill: "#e06c75", letter: "black" },
  green: { fill: "#98c379", letter: "black" },
  yellow: { fill: "#e5c07b", letter: "black" },
  blue: { fill: "#61afef", letter: "black" },
  magenta: { fill: "#c678dd", letter: "black" },
  cyan: { fill: "#56b6c2", letter: "black" },
  white: { fill: "#abb2bf", letter: "black" },
  "bright-black": { fill: "#5c6370", letter: "white" },
  "bright-red": { fill: "#ff8b94", letter: "black" },
  "bright-green": { fill: "#b5e890", letter: "black" },
  "bright-yellow": { fill: "#ffd98a", letter: "black" },
  "bright-blue": { fill: "#8cc8ff", letter: "black" },
  "bright-magenta": { fill: "#e2a0f5", letter: "black" },
  "bright-cyan": { fill: "#7fdbe6", letter: "black" },
  "bright-white": { fill: "#ffffff", letter: "black" },
};

/** The circle of a session whose colour is `colour`: bright black for one without a colour. */
export function circle(colour: string | null): Circle {
  return CIRCLES[colour ?? "bright-black"];
}
