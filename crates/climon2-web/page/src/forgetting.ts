// "Forget this browser" (resolution #1015, item 30; resolution #1014, item
// 24; threat model, "How a lost connection is handled"): the one act that
// deletes the browser's key. It also unregisters the notification worker.
// Nothing else on the page deletes the key: a refusal leaves it, and a
// completed pairing puts a new one in its place (store.ts).

/** What became of it: the key is deleted, or the browser could not delete it. */
export type Forgot = "forgotten" | "undeleted";

/** What a browser is to it. */
export type Browser = {
  /** Deletes the key that the browser keeps. */
  drop(): Promise<void>;
  /** Unregisters the notification worker. */
  withdraw(): Promise<void>;
};

/**
 * Deletes the browser's key, then unregisters its notification worker, and
 * says whether the key is gone. The worker is unregistered either way, and
 * what the browser answers to that decides nothing.
 */
export async function forgotten(browser: Browser): Promise<Forgot> {
  let said: Forgot = "forgotten";
  await browser.drop().catch(() => {
    said = "undeleted";
  });
  await browser.withdraw().catch(() => {});
  return said;
}
