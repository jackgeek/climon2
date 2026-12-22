// Give-up code: the one place a page test touches real time, as
// `crates/climon2-test-term/src/give_up.rs` is for the Rust tests. A test
// waits for an effect; the limit is minutes long and only ends a hung test.
import { setTimeout } from "node:timers/promises";

/** How long a wait lasts before its test is given up as hung, in ms. */
export const GIVE_UP = 300_000;

/** The pause between two polls, in ms. */
const PAUSE = 10;

/** Polls `find` until it gives something, and returns that. */
export async function waitFor<T>(what: string, find: () => Promise<T | undefined>): Promise<T> {
  const end = performance.now() + GIVE_UP;
  for (;;) {
    const found = await find();
    if (found !== undefined) {
      return found;
    }
    if (performance.now() > end) {
      throw new Error(`gave up waiting for ${what}`);
    }
    await setTimeout(PAUSE);
  }
}
