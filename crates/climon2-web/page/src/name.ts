// The name a browser suggests for itself when it pairs, such as
// `Safari, iPhone`: the browser and what it runs on, as far as it says. A
// browser does not tell a page the device's own name. The user can change
// the name where the pairing is approved.

/** A mark in what a browser calls itself, and what it tells. The first found counts. */
type Marks = readonly (readonly [mark: string, told: string])[];

const BROWSERS: Marks = [
  ["Firefox/", "Firefox"],
  ["FxiOS/", "Firefox"],
  ["Edg", "Edge"],
  ["Chrome/", "Chrome"],
  ["CriOS/", "Chrome"],
  ["Safari/", "Safari"],
];

const DEVICES: Marks = [
  ["iPhone", "iPhone"],
  ["iPad", "iPad"],
  ["Android", "Android"],
  ["Windows", "Windows"],
  ["Macintosh", "Mac"],
  ["Linux", "Linux"],
];

/** The name suggested for the browser that calls itself `userAgent`. */
export function suggested(userAgent: string): string {
  const told = (marks: Marks) => marks.find(([mark]) => userAgent.includes(mark))?.[1];
  return [told(BROWSERS), told(DEVICES)].filter((part) => part !== undefined).join(", ");
}
