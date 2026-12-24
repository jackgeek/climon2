// WMSG-05 of the web monitor acceptance documents, in the page's logic: a
// text in parts. Each expectation is written from the web view protocol's
// Parts and Framing.
import { expect, test } from "bun:test";
import { Run } from "../src/parts";

type Part = { type: string; id: number; number: number; text: string; last: boolean };

/** A run of `text` for the request 7, and the messages it sent since that was last read. */
function run(text: string) {
  const sent: string[] = [];
  const made = new Run((message) => sent.push(message), 7, text);
  return { run: made, sent: () => sent.splice(0) };
}

/** Every message of a run of `text`, each acknowledged as it comes. */
function all(text: string): string[] {
  const { run: made, sent } = run(text);
  const messages = sent();
  for (let number = 0; number < 400 && !made.sent; number += 1) {
    made.acknowledges(number);
    messages.push(...sent());
  }
  expect(made.sent).toBe(true);
  return messages;
}

const read = (messages: string[]): Part[] => messages.map((message) => JSON.parse(message));

test("a short text is one part, the last, and so is none at all", () => {
  for (const text of ['a\r\n"b"\u001b日😀', ""]) {
    const { run: made, sent } = run(text);
    expect(read(sent())).toEqual([{ type: "part", id: 7, number: 0, text, last: true }]);
    expect(made.sent).toBe(true);
  }
});

test("WMSG-05: a text is cut between whole characters into messages that fit, and is whole", () => {
  // One byte at the front moves every place where it could be cut.
  for (const text of ["x", "\u001b", "é", "日", "😀", "a😀", "aa😀", '"'].map((unit) => unit.repeat(100_000))) {
    for (const lead of ["", "a"]) {
      const messages = all(lead + text);
      const parts = read(messages);
      for (const message of messages) {
        const { length } = new TextEncoder().encode(message);
        expect(length).toBeLessThanOrEqual(65_536);
      }
      for (const [at, part] of parts.entries()) {
        expect([part.id, part.number, part.last]).toEqual([7, at, at === parts.length - 1]);
        expect(part.text).not.toBe("");
        expect(part.text.isWellFormed()).toBe(true);
      }
      expect(parts.map((part) => part.text).join("") === lead + text).toBe(true);
    }
  }
});

test("a character that lies on a cut goes whole into the next part", () => {
  // A quarter of 65,536 code units is what fits, and it ends inside a character.
  const [first, second] = read(all(`a${"😀".repeat(40_000)}`));
  expect(first.text).toHaveLength(16_383);
  expect(second.text.startsWith("😀")).toBe(true);
});

test("a message is filled to its last byte", () => {
  const empty = '{"type":"part","id":7,"number":0,"text":"","last":true}'.length;
  const fits = "x".repeat(65_536 - empty);
  expect(all(fits)).toHaveLength(1);
  expect(all(`${fits}x`)).toHaveLength(2);
});

test("WMSG-05: at most 8 parts are not acknowledged", () => {
  // Each part holds 32,768 letters: twice as many do not fit with the rest of a message.
  const { run: made, sent } = run("x".repeat(20 * 32_768));
  const numbers = () => read(sent()).map((part) => part.number);
  expect(numbers()).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
  expect(made.sent).toBe(false);
  made.acknowledges(0);
  expect(numbers()).toEqual([8]);
  // One stands for those before it too.
  made.acknowledges(4);
  expect(numbers()).toEqual([9, 10, 11, 12]);
  made.acknowledges(12);
  expect(numbers()).toEqual([13, 14, 15, 16, 17, 18, 19]);
  expect(made.sent).toBe(true);
  made.acknowledges(19);
  expect(numbers()).toEqual([]);
});
