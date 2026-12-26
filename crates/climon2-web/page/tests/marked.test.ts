// WTERM-10 of the web monitor acceptance documents, in the page's logic: the
// text of the session's own selection, for Copy selection outside Snapshot
// mode. The rows are xterm.js's, which a terminal of the test's own drew, and
// the selection is the test's. Each expectation is written from #1986, from
// "Copying" of text-selection.md and from the threat model.
import { expect, test } from "bun:test";
import { Terminal } from "@xterm/xterm";
import { Marked } from "../src/marked";

type Position = [x: number, y: number];

/** A terminal that drew `rows`, with what the user may select in it. `gives` is what it says is selected. */
async function terminal(rows: string, columns = 20) {
  const drawn = new Terminal({ cols: columns, rows: 6, scrollback: 10, allowProposedApi: true });
  const draws = (text: string) => new Promise<void>((done) => drawn.write(text, done));
  await draws(rows.replaceAll("\n", "\r\n"));
  let selected: { gives: string; start: Position; end: Position } | undefined;
  const heard: (() => void)[] = [];
  const renders: (() => void)[] = [];
  let changes = 0;
  const at = ([x, y]: Position) => ({ x, y });
  const marked = new Marked(
    {
      buffer: drawn.buffer,
      getSelection: () => selected?.gives ?? "",
      getSelectionPosition: () => selected && { start: at(selected.start), end: at(selected.end) },
      clearSelection() {
        selected = undefined;
        heard.forEach((hears) => hears());
      },
      onSelectionChange: (hears) => (heard.push(hears), { dispose() {} }),
      onRender: (hears) => (renders.push(() => hears({ start: 0, end: 5 })), { dispose() {} }),
    },
    () => (changes += 1),
  );
  return {
    marked,
    draws,
    changes: () => changes,
    selects(start: Position, end: Position, gives: string, says = true) {
      selected = { start, end, gives };
      heard.filter(() => says).forEach((hears) => hears());
    },
    /** What is selected is other text or elsewhere, and nothing says so but a rendering. */
    becomes(gives: string, start?: Position, end?: Position) {
      const now = selected as NonNullable<typeof selected>;
      selected = { gives, start: start ?? now.start, end: end ?? now.end };
    },
    renders: () => renders.forEach((hears) => hears()),
    selected: () => selected !== undefined,
  };
}

test("the selected text is the rows as they show, and each change between some and none is told once", async () => {
  const { marked, selects, changes } = await terminal("first row\nsecond\n\nlast one");
  expect([marked.any, marked.text, changes()]).toEqual([false, "", 0]);
  selects([6, 0], [4, 3], "row\nsecond\n\nlast");
  expect([marked.any, marked.text, changes()]).toEqual([true, "row\nsecond\n\nlast", 1]);
  selects([0, 1], [3, 1], "sec");
  expect([marked.text, changes()]).toEqual(["sec", 1]);
  marked.clear();
  expect([marked.any, marked.text, changes()]).toEqual([false, "", 2]);
});

test("the same place that is selected again after it was cleared is told as the page looks", async () => {
  const { marked, selects, changes } = await terminal("harmless");
  selects([0, 0], [8, 0], "harmless");
  marked.clear();
  expect([marked.any, changes()]).toEqual([false, 2]);
  selects([0, 0], [8, 0], "harmless", false);
  expect(marked.any).toBe(false);
  marked.looks();
  expect([marked.any, marked.text, changes()]).toEqual([true, "harmless", 3]);
});

test("a row that the terminal wrapped is one line, and a row's blank end is not copied", async () => {
  const { marked, selects } = await terminal("abcdefghijklmno\nx  y", 10);
  selects([2, 0], [10, 2], "cdefghijklmno\nx  y");
  expect(marked.text).toBe("cdefghijklmno\nx  y");
  // The terminal writes lines and spaces in its own way.
  selects([2, 0], [10, 2], "cdefghijklmno\r\nx\u00a0\u00a0y  ");
  expect(marked.text).toBe("cdefghijklmno\nx  y");
});

test("a selection that begins in a wrapped line's second row has nothing before it", async () => {
  const { marked, selects } = await terminal("abcdefghijklmno\nx  y", 10);
  selects([2, 1], [1, 2], "mno\nx");
  expect(marked.text).toBe("mno\nx");
});

test("a wide character that had no room at a row's end leaves no blank there, and a written one stays", async () => {
  const { marked, selects } = await terminal("abcdefghi日本\r\nabcdefghi z", 10);
  selects([0, 0], [4, 1], "abcdefghi日本");
  expect(marked.text).toBe("abcdefghi日本");
  selects([1, 2], [1, 3], "bcdefghi z");
  expect(marked.text).toBe("bcdefghi z");
});

test("rows that end in written blanks are still a run, however the terminal ends its lines", async () => {
  const { marked, selects } = await terminal("abc  \ndefgh\nij");
  for (const end of ["\n", "\r\n"]) {
    selects([1, 0], [2, 2], ["bc  ", "defgh", "ij"].join(end));
    expect(marked.text).toBe("bc\ndefgh\nij");
  }
});

test("a rectangle is copied as one, whichever way it was drawn, and its rows are apart", async () => {
  const { marked, selects } = await terminal("abcdefghijklmno\nrow three", 10);
  for (const [start, end] of [[[2, 0], [5, 2]], [[5, 0], [2, 2]]] as [Position, Position][]) {
    selects(start, end, "cde\nmno\nw t");
    expect(marked.text).toBe("cde\nmno\nw t");
  }
  // As many rows as a run would have.
  const plain = await terminal("abcdef\nghijkl");
  plain.selects([1, 0], [3, 1], "bc\nhi");
  expect(plain.marked.text).toBe("bc\nhi");
});

test("a concealed cell is a space, a wide character is one, and what draws nothing is left out", async () => {
  const { marked, selects } = await terminal("a\x1b[8msecret\x1b[0mb 日本 z\u200b!");
  selects([0, 0], [20, 0], "asecretb 日本 z\u200b!");
  expect(marked.text).toBe("a      b 日本 z!");
  const blank = await terminal("\x1b[8msecret\x1b[0m\x1b[3Cx");
  blank.selects([0, 0], [10, 0], "secret   x");
  expect(blank.marked.text).toBe("         x");
});

test("a selection whose cells show something else is ended, and never copied", async () => {
  const { marked, selects, becomes, renders, selected, changes } = await terminal("harmless");
  selects([0, 0], [8, 0], "harmless");
  renders();
  expect(selected()).toBe(true);
  becomes("changed!");
  renders();
  expect([selected(), marked.any, changes()]).toEqual([false, false, 2]);
  // Also when nothing was drawn between.
  selects([0, 0], [8, 0], "harmless");
  becomes("changed!");
  expect(marked.text).toBe("");
  expect(selected()).toBe(false);
});

test("a selection stays while its end is dragged, and where its rows move together", async () => {
  const { marked, selects, becomes, renders, selected } = await terminal("harmless\nharmless");
  const moves: [Position, Position][] = [[[0, 0], [4, 0]], [[1, 0], [8, 0]], [[0, 0], [8, 1]]];
  for (const [start, end] of moves) {
    selects([0, 0], [8, 0], "harmless");
    becomes("harm", start, end);
    renders();
    expect(selected()).toBe(true);
  }
  selects([0, 0], [8, 0], "harmless");
  becomes("harmless", [0, 1], [8, 1]);
  renders();
  expect(marked.text).toBe("harmless");
  // It moved, and its text is another.
  becomes("changed!", [0, 2], [8, 2]);
  renders();
  expect(selected()).toBe(false);
});
