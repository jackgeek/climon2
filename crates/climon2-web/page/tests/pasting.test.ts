// WTERM-05 and WTERM-06 of the web monitor acceptance documents, in the
// page's logic: the messages of a paste, and what the user is told of one
// that is not sent. Each expectation is written from the web view
// protocol's pages of `paste`, `part`, `part_ack` and `result`.
import { expect, test } from "bun:test";
import { Pasting } from "../src/pasting";

const seen = { session: "0b7c", restoration: 2 };
const MIB = 1_048_576;

/** The pastes of a connection whose next request is 3, and what came of them since that was last read. */
function pasting() {
  const sent: string[] = [];
  const said: string[] = [];
  let last = 2;
  const made = new Pasting(
    (message) => sent.push(message),
    () => {
      last += 1;
      return last;
    },
    (text) => said.push(text),
  );
  return {
    pasting: made,
    sent: () => sent.splice(0).map((message) => JSON.parse(message)),
    said: () => said.splice(0),
  };
}

const ack = (id: number, number: number) => ({ type: "part_ack" as const, id, number });
const result = (id: number, code?: string) => ({
  type: "result" as const,
  id,
  error: code ? { code, text: null } : null,
});

test("a paste is a request, and then its text as it is", () => {
  const { pasting: made, sent, said } = pasting();
  made.pastes(seen, 'one\r\n"two"\t\u001b日😀');
  expect(sent()).toEqual([
    { type: "paste", id: 3, session: "0b7c", restoration: 2 },
    { type: "part", id: 3, number: 0, text: 'one\r\n"two"\t\u001b日😀', last: true },
  ]);
  // Half a character would be no JSON text to the web monitor.
  made.pastes(seen, "a\ud83d!");
  expect(sent()[1]).toEqual({ type: "part", id: 4, number: 0, text: "a\ufffd!", last: true });
  expect(said()).toEqual([]);
});

test("WTERM-06: a paste of 1 MiB is sent whole, and nothing of one a byte over", () => {
  // The limit is one of bytes, and not of characters.
  for (const unit of ["x", "é"]) {
    const text = unit.repeat(MIB / new TextEncoder().encode(unit).length);
    const { pasting: made, sent, said } = pasting();
    // Whether one can go is asked without sending it, and is said the same.
    expect(made.takes(text)).toBe(true);
    expect(said()).toEqual([]);
    expect(made.takes(`${text}x`)).toBe(false);
    expect(said()).toEqual(["Paste not sent: it is over the limit of 1 MiB"]);
    made.pastes(seen, `${text}x`);
    expect(sent()).toEqual([]);
    expect(said()).toEqual(["Paste not sent: it is over the limit of 1 MiB"]);
    expect(made.types()).toBe(true);
    // The request that was not made has no number.
    made.pastes(seen, text);
    const messages = sent();
    expect(messages.shift()).toEqual({ type: "paste", id: 3, ...seen });
    for (let number = 0; number < 100 && !messages.at(-1).last; number += 1) {
      made.acknowledged(ack(3, number));
      messages.push(...sent());
    }
    expect(messages.map((part) => part.text).join("") === text).toBe(true);
    expect(said()).toEqual([]);
  }
});

test("WTERM-06: nothing is typed or pasted while a paste still has to go", () => {
  const { pasting: made, sent, said } = pasting();
  expect(made.types()).toBe(true);
  made.acknowledged(ack(3, 0));
  made.pastes(seen, "x".repeat(9 * 32_768));
  expect(sent()).toHaveLength(9);
  expect(made.types()).toBe(false);
  expect(said()).toEqual(["Input not sent: a paste is under way"]);
  made.pastes(seen, "more");
  expect(said()).toEqual(["Paste not sent: another paste is under way"]);
  expect(made.takes("")).toBe(false);
  expect(said()).toEqual(["Paste not sent: another paste is under way"]);
  expect(sent()).toEqual([]);
  made.acknowledged(ack(3, 0));
  expect(sent()).toHaveLength(1);
  // All of it is sent: what is typed now comes after it.
  expect(made.types()).toBe(true);
  made.pastes(seen, "more");
  expect(sent()[0].id).toBe(4);
  expect(said()).toEqual([]);
});

test("WTERM-06: a paste that was refused is said, and no other request", () => {
  const { pasting: made, said } = pasting();
  made.pastes(seen, "one");
  made.pastes(seen, "two");
  made.answered(result(2, "unavailable"));
  made.answered(result(3));
  expect(said()).toEqual([]);
  made.answered(result(4, "unavailable"));
  expect(said()).toEqual(["Paste not sent: the session takes no paste now"]);
  made.answered(result(4, "unavailable"));
  expect(said()).toEqual([]);
});
