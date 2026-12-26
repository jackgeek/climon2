// WKEY-07 of the web monitor acceptance documents, in the page's logic: when
// the page goes to a session by the attention jump, and what it says when
// there is none. Each expectation is written from that row and from the web
// view protocol's page for `attention_jump`.
import { expect, test } from "bun:test";
import { Jump } from "../src/jump";
import type { Result } from "../src/messages";

const NONE = "No sessions need attention";
const result = (id: number, text?: string | null): Result => ({
  type: "result",
  id,
  error: text === undefined ? null : { code: "unavailable", text },
});

/** A jump whose requests have the numbers from 5, and how often the page went to a session. */
function jumping() {
  const seen = { asked: 0, went: 0 };
  const jump = new Jump(
    () => {
      seen.asked += 1;
      return 4 + seen.asked;
    },
    () => {
      seen.went += 1;
    },
  );
  return { jump, seen };
}

test("WKEY-07: the page goes to the session once the web monitor went there, and not before", () => {
  const { jump, seen } = jumping();
  jump.asks();
  expect(seen).toEqual({ asked: 1, went: 0 });
  // The answer to another request.
  expect(jump.answered(result(4))).toBeUndefined();
  expect(seen.went).toBe(0);
  expect(jump.answered(result(5))).toBeUndefined();
  expect(seen).toEqual({ asked: 1, went: 1 });
  // A request has one answer.
  jump.answered(result(5));
  expect(seen.went).toBe(1);
});

test("WKEY-07: with no session to go to the page goes nowhere and says why", () => {
  const { jump, seen } = jumping();
  jump.asks();
  expect(jump.answered(result(4, "Another request's"))).toBeUndefined();
  expect(jump.answered(result(5, NONE))).toBe(NONE);
  jump.asks();
  expect(jump.answered(result(6, null))).toBeUndefined();
  expect(seen).toEqual({ asked: 2, went: 0 });
});

test("a key that is pressed twice has both its answers heard", () => {
  const { jump, seen } = jumping();
  jump.asks();
  jump.asks();
  jump.answered(result(5));
  expect(seen.went).toBe(1);
  expect(jump.answered(result(6, NONE))).toBe(NONE);
});

test("another connection answers no jump that was asked for before it", () => {
  const { jump, seen } = jumping();
  jump.asks();
  jump.renews();
  expect(jump.answered(result(5, NONE))).toBeUndefined();
  expect(jump.answered(result(5))).toBeUndefined();
  expect(seen.went).toBe(0);
});
