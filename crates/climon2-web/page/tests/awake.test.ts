// When the page has the browser keep the screen on (#1934). The browser is a
// stand-in that answers when the test says so, as a real one answers in its
// own time, may refuse, and takes a lock back whenever it likes.
import { expect, test } from "bun:test";
import { Awake } from "../src/awake";

class Lock {
  released = false;
  /** How often the page let go of it. */
  gone = 0;
  release(): Promise<void> {
    this.released = true;
    this.gone += 1;
    return Promise.resolve();
  }
}

/** A browser that keeps each request until the test answers it. */
function browser() {
  const requests: PromiseWithResolvers<Lock>[] = [];
  const awake = new Awake(() => {
    const request = Promise.withResolvers<Lock>();
    requests.push(request);
    return request.promise;
  });
  /** What waits for an answer has gone on. */
  const settled = async () => {
    for (let turn = 0; turn < 5; turn += 1) {
      await Promise.resolve();
    }
  };
  return {
    awake,
    asked: () => requests.length,
    /** The browser gives the lock last asked for. */
    async gives(lock = new Lock()): Promise<Lock> {
      requests.at(-1)?.resolve(lock);
      await settled();
      return lock;
    },
    async refuses(): Promise<void> {
      requests.at(-1)?.reject(new DOMException("no", "NotAllowedError"));
      await settled();
    },
  };
}

test("a lock is asked for once, held while it is wanted, and let go", async () => {
  const { awake, asked, gives } = browser();
  awake.wants(false);
  expect(asked()).toBe(0);
  awake.wants(true);
  awake.wants(true);
  expect(asked()).toBe(1);
  const lock = await gives();
  awake.wants(true);
  expect([asked(), lock.released]).toEqual([1, false]);
  awake.wants(false);
  awake.wants(false);
  expect(lock.gone).toBe(1);
  awake.wants(true);
  expect(asked()).toBe(2);
  const next = await gives();
  expect([next.released, lock.gone]).toEqual([false, 1]);
});

test("a lock that comes when it is wanted no longer is let go at once", async () => {
  const { awake, asked, gives } = browser();
  awake.wants(true);
  awake.wants(false);
  const lock = await gives();
  expect([asked(), lock.gone]).toEqual([1, 1]);
  // Nothing of it is held: it is asked for as at first.
  awake.wants(true);
  expect(asked()).toBe(2);
  expect((await gives()).released).toBe(false);
});

test("there is one request at a time, and its lock serves whoever wants one when it comes", async () => {
  const { awake, asked, gives } = browser();
  awake.wants(true);
  awake.wants(false);
  awake.wants(true);
  expect(asked()).toBe(1);
  const lock = await gives();
  expect([asked(), lock.released]).toEqual([1, false]);
  awake.wants(false);
  expect(lock.gone).toBe(1);
});

test("a request that failed because the page went away is made again if the page came back meanwhile", async () => {
  for (const taken of [false, true]) {
    const { awake, asked, gives, refuses } = browser();
    awake.wants(true);
    awake.wants(false);
    awake.wants(true);
    if (taken) {
      // The browser gave the lock and took it back before the page heard.
      const lock = new Lock();
      lock.released = true;
      await gives(lock);
    } else {
      await refuses();
    }
    expect(asked()).toBe(2);
    const lock = await gives();
    expect([asked(), lock.released]).toEqual([2, false]);
  }
});

test("a browser that refuses is asked again only when a lock is wanted anew", async () => {
  const { awake, asked, gives, refuses } = browser();
  awake.wants(true);
  await refuses();
  awake.wants(true);
  expect(asked()).toBe(1);
  awake.wants(false);
  awake.wants(true);
  expect(asked()).toBe(2);
  const lock = await gives();
  awake.wants(false);
  expect(lock.gone).toBe(1);
});

test("a lock that the browser took back is asked for again when one is wanted anew", async () => {
  const { awake, asked, gives } = browser();
  awake.wants(true);
  const lock = await gives();
  lock.released = true;
  awake.wants(true);
  expect(asked()).toBe(1);
  awake.wants(false);
  awake.wants(true);
  expect(asked()).toBe(2);
});
