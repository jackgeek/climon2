// WSIGN-13 of the web monitor acceptance documents, in the page's logic:
// what "Forget this browser" does, and in which order. Its expectations
// are written from that row, from resolution #1015, item 30, and from
// resolution #1014, item 24.
import { expect, test } from "bun:test";
import { forgotten } from "../src/forgetting";

/** A browser that notes what is done to it, and fails at `fails`. */
function browser(fails: string[] = []) {
  const did: string[] = [];
  const does = (what: string) => async () => {
    did.push(what);
    if (fails.includes(what)) {
      throw new Error(`${what} failed`);
    }
  };
  return { did, browser: { drop: does("drop"), withdraw: does("withdraw") } };
}

test("forgetting deletes the key first, then unregisters the notification worker", async () => {
  const { did, browser: own } = browser();
  expect(await forgotten(own)).toBe("forgotten");
  expect(did).toEqual(["drop", "withdraw"]);
});

test("a key that could not be deleted is said so, and the worker is unregistered all the same", async () => {
  const { did, browser: own } = browser(["drop"]);
  expect(await forgotten(own)).toBe("undeleted");
  expect(did).toEqual(["drop", "withdraw"]);
});

test("a worker that could not be unregistered does not make the key less deleted", async () => {
  const { did, browser: own } = browser(["withdraw"]);
  expect(await forgotten(own)).toBe("forgotten");
  expect(did).toEqual(["drop", "withdraw"]);
  const both = browser(["drop", "withdraw"]);
  expect(await forgotten(both.browser)).toBe("undeleted");
});

test("the worker is not touched before the key is gone", async () => {
  const did: string[] = [];
  let dropped = () => {};
  const over = forgotten({
    drop: () =>
      new Promise((resolve) => {
        dropped = () => resolve();
      }),
    withdraw: async () => void did.push("withdraw"),
  });
  await new Promise((resolve) => queueMicrotask(() => queueMicrotask(() => resolve(undefined))));
  expect(did).toEqual([]);
  dropped();
  expect(await over).toBe("forgotten");
  expect(did).toEqual(["withdraw"]);
});
