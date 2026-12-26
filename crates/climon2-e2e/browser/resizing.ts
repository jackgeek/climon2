// When a session is given another size: once for each change of the room it
// has, after that has settled, and never without one.
import { type Page, expect } from "@playwright/test";
import { drawing } from "./drawn";
import type { Frames } from "./frames";
import type { Clocks } from "./harness";
import { REST, noticed } from "./room";

/** Lets a long time pass, in which nothing may still be waiting to be reported. */
export async function long(page: Page, clocks: Clocks): Promise<void> {
  await noticed(page);
  await clocks.advance(10 * REST);
}

/**
 * Does `act`, which changes the room of the session, and holds that the
 * session is given one new size: none until the room has kept its size for
 * `REST`, one then, and none later.
 */
export async function resizesOnce(page: Page, clocks: Clocks, frames: Frames, act: () => Promise<void>) {
  await long(page, clocks);
  const [sizes, pictures] = [frames.sizes.length, frames.shows.length];
  await act();
  await noticed(page);
  await clocks.advance(REST - 1);
  expect(frames.sizes.length, "no size before it settled").toBe(sizes);
  await clocks.advance(1);
  await drawing(clocks, "the session to come at its new size", async () =>
    frames.shows.length > pictures ? true : undefined,
  );
  await long(page, clocks);
  expect(frames.sizes.length, "one new size").toBe(sizes + 1);
  expect(frames.shows.length, "one new picture").toBe(pictures + 1);
  expect(frames.latest).toMatchObject(frames.sizes[sizes]);
}

/** Does `act`, and holds that the session keeps its size. */
export async function keepsSize(page: Page, clocks: Clocks, frames: Frames, act: () => Promise<void>) {
  await long(page, clocks);
  const [sizes, pictures] = [frames.sizes.length, frames.shows.length];
  await act();
  await long(page, clocks);
  expect([frames.sizes.length, frames.shows.length]).toEqual([sizes, pictures]);
}
