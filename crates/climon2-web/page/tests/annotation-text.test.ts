// WANN-06 of the web monitor acceptance documents in the page's logic: what
// the fields of a name and a note take. Each expectation is written from
// resolution #1138 (item 18), the owner's decision on #1455, the monitor's
// annotations document ("Saving", Limits) and the limits of the web view
// protocol's `annotations_set`.
import { expect, test } from "bun:test";
import { Entry, type Typed } from "../src/annotation-text";

/** A field of the page that holds `value`, with `from` to `to` selected, or the cursor at its end. */
function field(kind: Typed, value = "", from = value.length, to = from) {
  const input = {
    value: "",
    selectionStart: from,
    selectionEnd: to,
    written: 0,
    setSelectionRange(start: number, end: number) {
      [input.selectionStart, input.selectionEnd] = [start, end];
      input.written += 1;
    },
  };
  const entry = new Entry(kind, input);
  expect(entry.text).toBe("");
  entry.shows(value);
  return {
    entry,
    input,
    /** The browser puts `text` in the place of what is selected, and the cursor after it. */
    types(text: string) {
      const { selectionStart: start, selectionEnd: end } = input;
      input.value = input.value.slice(0, start) + text + input.value.slice(end);
      input.selectionStart = input.selectionEnd = start + text.length;
      entry.changed();
    },
    /** What it holds and where the cursor is. */
    holds: () => [input.value, input.selectionStart, input.selectionEnd],
  };
}

test("WANN-06: a name takes 64 characters and a note 4,096 bytes, and a key past that is ignored", () => {
  for (const [kind, full] of [
    ["name", "n".repeat(64)],
    ["name", "\u{1f600}".repeat(64)],
    ["note", "n".repeat(4096)],
    ["note", "é".repeat(2048)],
    ["note", "\u{1f600}".repeat(1024)],
  ] as const) {
    const one = [...full][0];
    const { entry, types, holds } = field(kind, full.slice(one.length));
    types(one);
    expect(entry.text).toBe(full);
    types(one);
    expect([entry.text, ...holds()]).toEqual([full, full, full.length, full.length]);
  }
});

test("WANN-06: what is not taken leaves the text and the cursor as they were, wherever that is", () => {
  const full = "a".repeat(63);
  const mine = field("name", full, 10);
  mine.types("\u{1f600}");
  const now = `${"a".repeat(10)}\u{1f600}${"a".repeat(53)}`;
  expect(mine.holds()).toEqual([now, 12, 12]);
  mine.types("bc");
  expect(mine.holds()).toEqual([now, 12, 12]);
  // A text of an input method in the place of a selection is taken whole or not at all.
  const selected = field("name", full, 1, 3);
  selected.types("xxxx");
  expect([selected.entry.text, selected.input.value]).toEqual([full, full]);
  expect(selected.input.selectionEnd).toBe(3);
  selected.input.selectionStart = 1;
  selected.types("xxx");
  expect(selected.holds()).toEqual([`axxx${"a".repeat(60)}`, 4, 4]);
});

test("a text that is taken as it is is not written again", () => {
  const { entry, input, types } = field("note", "a\nb\tc", 1);
  types("  ");
  expect([entry.text, input.written]).toEqual(["a  \nb\tc", 0]);
  input.value = "held";
  const writes: string[] = [];
  Object.defineProperty(input, "value", { get: () => "held", set: (value: string) => writes.push(value) });
  entry.shows("held");
  expect([entry.text, writes]).toEqual(["held", []]);
  entry.shows("other");
  expect(writes).toEqual(["other"]);
});

test("WANN-06: a control character that comes with a text is not taken", () => {
  const name = field("name", "ab", 1);
  name.types("\u0000x\u0085\u007f");
  expect(name.holds()).toEqual(["axb", 2, 2]);
  const note = field("note", "ab", 1);
  note.types("\u001b[\n\t");
  expect(note.holds()).toEqual(["a[\n\tb", 4, 4]);
});

test("WANN-06: a paste is cleaned: a name is one line, and a note keeps its lines and tabs", () => {
  const pasted = "one\r\ntwo\rthree\nfour\tfive\u0000\u001b\u007f\u009f";
  const name = field("name");
  name.entry.pastes(pasted);
  expect(name.entry.text).toBe("one two three four five");
  const note = field("note");
  note.entry.pastes(pasted);
  expect(note.entry.text).toBe("one\ntwo\nthree\nfour\tfive");
});

test("WANN-06: a paste is cut to the longest start that fits, on whole characters, in the place of the selection", () => {
  const name = field("name", `${"a".repeat(62)}bcd`.slice(0, 64), 10, 12);
  name.entry.pastes("\u{1f600}\u{1f601}\u{1f602}");
  const kept = `${"a".repeat(10)}\u{1f600}\u{1f601}${"a".repeat(50)}bc`;
  expect(name.holds()).toEqual([kept, 14, 14]);
  expect(name.entry.text).toBe(kept);
  // One byte of room is none for a character of two.
  const note = field("note", "n".repeat(4092), 4092);
  note.entry.pastes("aéé");
  expect(note.holds()).toEqual([`${"n".repeat(4092)}aé`, 4094, 4094]);
  note.entry.pastes("é");
  expect(note.entry.text).toHaveLength(4094 + 0);
  note.entry.pastes("b");
  expect(note.entry.text.endsWith("éb")).toBe(true);
  note.entry.pastes("b");
  expect(new TextEncoder().encode(note.entry.text)).toHaveLength(4096);
});

test("half a character that is pasted is a whole one", () => {
  const { entry } = field("note");
  entry.pastes("a\ud83d");
  expect(entry.text).toBe("a\ufffd");
});
