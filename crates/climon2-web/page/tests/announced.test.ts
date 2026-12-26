// WACC-05 of the web monitor acceptance documents in the page's logic: each
// text is an element of its own in the live region, so that a screen reader
// says it, and says it once.
import { expect, test } from "bun:test";
import { Announced, MOST } from "../src/announced";

/** A live region that knows only what it may be used for. */
function region() {
  const lines: { name: string; attributes: Record<string, string>; textContent: string; remove(): void }[] = [];
  const made = {
    children: lines,
    ownerDocument: {
      createElement(name: string) {
        const line = { name, textContent: "", attributes: {} as Record<string, string>, setAttribute: (name: string, value: string) => void (line.attributes[name] = value), remove: () => void lines.splice(lines.indexOf(line), 1) };
        return line;
      },
    },
    append: (line: (typeof lines)[number]) => void lines.push(line),
    replaceChildren: () => void lines.splice(0),
  };
  return { announced: new Announced(made as never), lines, says: () => lines.map(({ textContent }) => textContent) };
}

test("wacc_05: each text is said in an element of its own, also one that says the same", () => {
  const { announced, lines, says } = region();
  announced.says("Ctrl released");
  const [first] = lines;
  announced.says("Ctrl released");
  expect(says()).toEqual(["Ctrl released", "Ctrl released"]);
  // What was said is not touched, or it would be said again.
  expect(lines[0]).toBe(first);
  expect(lines[1]).not.toBe(first);
  expect(first.name).toBe("p");
  // It may be what a session calls itself, and is a place of supplied.ts for that.
  expect(first.attributes).toEqual({ "data-plain": "announced", dir: "auto" });
});

test("wacc_05: the latest few stay, and none once the web view is gone", () => {
  const { announced, says } = region();
  for (const text of ["1", "2", "3", "4"]) {
    announced.says(text);
  }
  expect([says(), MOST]).toEqual([["1", "2", "3", "4"], 4]);
  announced.says("5");
  expect(says()).toEqual(["2", "3", "4", "5"]);
  announced.clear();
  expect(says()).toEqual([]);
});
