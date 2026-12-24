// WTERM-05 of the web monitor acceptance documents, in the page's logic: the
// messages of a paste. Each expectation is written from the web view
// protocol's pages of `paste` and `part`.
import { expect, test } from "bun:test";
import { pasting } from "../src/pasting";

const about = { id: 3, session: "0b7c", restoration: 2 };

test("a paste is a request, and one part with its text as it is", () => {
  const messages = pasting(about, 'one\r\n"two"\t\u001b日😀').map((message) => JSON.parse(message));
  expect(messages).toEqual([
    { type: "paste", id: 3, session: "0b7c", restoration: 2 },
    { type: "part", id: 3, number: 0, text: 'one\r\n"two"\t\u001b日😀', last: true },
  ]);
  // Half a character would be no JSON text to the web monitor.
  expect(JSON.parse(pasting(about, "a\ud83d!")[1]).text).toBe("a\ufffd!");
});

test("a paste that does not fit one message is not sent at all", () => {
  const empty = '{"type":"part","id":3,"number":0,"text":"","last":true}'.length;
  const room = 65_536 - empty;
  expect(pasting(about, "x".repeat(room))[1]).toHaveLength(65_536);
  expect(pasting(about, "x".repeat(room + 1))).toEqual([]);
  // Bytes count, and not characters.
  expect(pasting(about, "é".repeat(room / 2 + 1))).toEqual([]);
});
