// User story 111 of spec #1300: the session is resized once, when a drag or
// a panel has settled. The timer is Bun's fake one, which the test moves.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { REST, Settled } from "../src/settled";

beforeEach(() => {
  jest.useFakeTimers();
});
afterEach(() => {
  jest.useRealTimers();
});

/** A settled value, and what it handed on since that was last read. */
function settled() {
  const taken: number[] = [];
  const value = new Settled<number>((one) => taken.push(one));
  return { value, taken: () => taken.splice(0) };
}

test("the first value is handed on at once, and once", () => {
  const { value, taken } = settled();
  value.changed(1);
  expect(taken()).toEqual([1]);
  jest.advanceTimersByTime(10 * REST);
  expect(taken()).toEqual([]);
});

test("a value that changes in steps is handed on once, when it has stopped changing", () => {
  const { value, taken } = settled();
  value.changed(1);
  taken();
  for (const step of [2, 3, 4]) {
    value.changed(step);
    jest.advanceTimersByTime(REST - 1);
    expect(taken()).toEqual([]);
  }
  jest.advanceTimersByTime(1);
  expect(taken()).toEqual([4]);
  jest.advanceTimersByTime(10 * REST);
  expect(taken()).toEqual([]);
  value.changed(5);
  jest.advanceTimersByTime(REST);
  expect(taken()).toEqual([5]);
});

test("nothing is handed on while the user holds the edge, however long they stop", () => {
  const { value, taken } = settled();
  value.changed(1);
  taken();
  // A change that was already waiting waits on.
  value.changed(2);
  value.hold();
  jest.advanceTimersByTime(10 * REST);
  value.changed(3);
  jest.advanceTimersByTime(10 * REST);
  expect(taken()).toEqual([]);
  value.release();
  expect(taken()).toEqual([]);
  // The last step may still come after the user let go.
  jest.advanceTimersByTime(REST - 1);
  value.changed(4);
  jest.advanceTimersByTime(REST - 1);
  expect(taken()).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(taken()).toEqual([4]);
  // And where none comes, the one from before does.
  value.hold();
  value.changed(5);
  value.release();
  jest.advanceTimersByTime(REST);
  expect(taken()).toEqual([5]);
});

test("a hold that changed nothing hands nothing on", () => {
  const { value, taken } = settled();
  value.changed(1);
  taken();
  value.hold();
  value.release();
  jest.advanceTimersByTime(10 * REST);
  expect(taken()).toEqual([]);
});

test("a stopped one hands nothing on any more", () => {
  const { value, taken } = settled();
  value.changed(1);
  taken();
  value.changed(2);
  value.stop();
  value.changed(3);
  jest.advanceTimersByTime(10 * REST);
  expect(taken()).toEqual([]);
  // The user lets go of what they held.
  value.release();
  jest.advanceTimersByTime(10 * REST);
  expect(taken()).toEqual([]);
});
