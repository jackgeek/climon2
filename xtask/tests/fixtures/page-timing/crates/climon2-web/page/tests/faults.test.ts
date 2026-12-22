// A unit test of the page with every fault of real time.
import { expect, jest, setDefaultTimeout, test } from "bun:test";
import { setTimeout as pause } from "timers/promises"; // fault: sleep

setDefaultTimeout(100); // fault: chosen-limit
jest.setTimeout(100); // fault: chosen-limit

test("sleeps", async () => {
  await Bun.sleep(100); // fault: sleep
  Bun.sleepSync(100); // fault: sleep
  await new Promise((resolve) => setTimeout(resolve, 100)); // fault: sleep
  setInterval(() => {}, 100); // fault: sleep
});

test("reads the real clock", () => {
  Date.now(); // fault: real-clock
  new Date(); // fault: real-clock
  performance.now(); // fault: real-clock
  Bun.nanoseconds(); // fault: real-clock
});

test("takes a limit", () => {}, 100); // fault: chosen-limit
test("takes a limit by name", () => {}, { timeout: 100 }); // fault: chosen-limit

test("moves a clock of its own", () => {
  jest.useFakeTimers();
  jest.advanceTimersByTime(100);
  expect(new Date(100).getTime()).toBe(100);
});
