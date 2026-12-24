// The pairing page in real browsers (#1336): a browser pairs with a code of
// `c2 web pair`, signs in with a key it cannot export, and keeps nothing
// else (WSIGN-03, WSIGN-04).
import type { Page } from "@playwright/test";
import { type Clocks, expect, test } from "../harness";
import { ASK_EVERY, approve, checkNumber, enterCode, pair, shownCode, signedIn } from "../pairing";

/** What a browser suggests as its name, by Playwright's name for it. */
const SUGGESTED = { chromium: "Chrome, Linux", firefox: "Firefox, Linux", webkit: "Safari, Mac" };

const MINUTE = 60_000;

/** Counts the answers that `page` gets when it asks after its pairing. */
function statusAnswers(page: Page): { results: string[] } {
  const answers = { results: [] as string[] };
  page.on("response", async (response) => {
    if (response.url().includes("/pair/status")) {
      answers.results.push((await response.json()).result);
    }
  });
  return answers;
}

/**
 * Lets the browser ask after its pairing until it is answered `result`. It
 * asks two seconds after its last answer came, so more than one step of
 * the clocks may pass before it does.
 */
async function answered(clocks: Clocks, answers: { results: string[] }, result: string) {
  await expect
    .poll(async () => {
      await clocks.advance(ASK_EVERY);
      return answers.results.at(-1);
    })
    .toBe(result);
}

/**
 * Pastes `text` into the box that has the focus, from the clipboard: the
 * text is typed into a field of the test's own, and cut from it.
 */
async function paste(page: Page, text: string): Promise<void> {
  await page.evaluate(() => {
    const scratch = document.createElement("textarea");
    scratch.id = "scratch";
    document.body.append(scratch);
  });
  await page.locator("#scratch").fill(text);
  await page.locator("#scratch").press("ControlOrMeta+a");
  await page.locator("#scratch").press("ControlOrMeta+x");
  await expect(page.locator("#scratch")).toHaveValue("");
  await page.evaluate(() => document.getElementById("scratch")?.remove());
  await page.locator("#pairing .box").first().press("ControlOrMeta+v");
}

/** How many records the browser's databases hold, all told. */
function keptRecords(page: Page): Promise<number> {
  return page.evaluate(async () => {
    const done = <T>(request: IDBRequest<T>) =>
      new Promise<T>((resolve, reject) => {
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
    let records = 0;
    for (const { name } of await indexedDB.databases()) {
      const database = await done(indexedDB.open(name as string));
      for (const store of database.objectStoreNames) {
        records += await done(database.transaction(store).objectStore(store).count());
      }
      database.close();
    }
    return records;
  });
}

/** The ways a user enters the code `ABCD EFGH`, and approves the browser. */
const WAYS = [
  { how: "typed with a space", typed: (code: string) => code, press: "click", name: undefined },
  {
    how: "typed with a hyphen",
    typed: (code: string) => code.replace(" ", "-"),
    press: "keys",
    name: "My phone",
  },
  {
    how: "typed in lower case",
    typed: (code: string) => code.replace(" ", "").toLowerCase(),
    press: "keys",
    name: undefined,
  },
  { how: "pasted", typed: undefined, press: "click", name: "Büro-Laptop" },
] as const;

for (const { how, typed, press, name } of WAYS) {
  test(`WSIGN-04 a code ${how} pairs the browser once it is approved @all`, async ({
    page,
    web,
    clocks,
    used,
    browserName,
  }) => {
    await page.goto(web.address);
    await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
    await expect(page.locator("#terminal")).toBeHidden();
    const terminal = web.terminal(["web", "pair"]);
    const code = await shownCode(terminal, used);

    if (typed) {
      await enterCode(page, typed(code));
    } else {
      await expect(page.locator("#pairing .box").first()).toBeFocused();
      await paste(page, `  ${code}\n`);
      await page.keyboard.press("Enter");
    }

    // Both sides show the same six digits, each by its own reckoning, and
    // the page shows them as text.
    const number = await checkNumber(page);
    await expect(page.getByText(number, { exact: true })).toBeVisible();
    const dialog = await terminal.shows("[> Cancel <]");
    expect(dialog).toContain(`Name: "${SUGGESTED[browserName]}"`);

    // Entering the code admits nobody, however long the browser asks.
    const answers = statusAnswers(page);
    await answered(clocks, answers, "waiting");
    expect(await web.paired()).toEqual([]);
    expect(await keptRecords(page)).toBe(0);
    await expect(page.locator("#terminal")).toBeHidden();

    const paired = await approve(terminal, number, press, name);
    expect(paired).toBe(name ?? SUGGESTED[browserName]);
    await answered(clocks, answers, "paired");
    await signedIn(page);
    await expect(page.locator("#sessions li")).toHaveCount(0);
    expect(answers.results.slice(0, -1).every((result) => result === "waiting")).toBe(true);
    const browsers = await web.paired();
    expect(browsers.map((browser) => browser.name)).toEqual([paired]);
    expect(browsers[0].address).toBe(web.address.slice(0, -1));
  });
}

test("WSIGN-04 Enter alone admits nobody, and neither does another code @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await page.goto(web.address);
  const terminal = web.terminal(["web", "pair"]);
  const code = await shownCode(terminal, used);

  // Another code than the one shown.
  const reversed = [...code].reverse().join("");
  const wrong = reversed === code ? "2345 6789" : reversed;
  used.pairingCode(wrong);
  await enterCode(page, wrong);
  await expect(page.locator("#pairing-said")).toHaveText(/^That code was not accepted\./);
  await expect(page.locator("#pairing-number")).toBeHidden();
  expect(await terminal.screen()).not.toContain("Check number");

  // The right code, and Enter in the dialog, where Cancel is chosen.
  await enterCode(page, code);
  await checkNumber(page);
  await terminal.shows("[> Cancel <]");
  await terminal.dialogReadsKeys();
  await terminal.send("\r");
  await terminal.shows("the pairing was cancelled; no browser was paired");
  expect(await terminal.exit()).toBe(125);

  await clocks.advance(ASK_EVERY);
  await expect(page.locator("#pairing-said")).toHaveText(/^The pairing ended/);
  await expect(page.locator("#pairing .box").first()).toBeFocused();
  await expect(page.locator("#terminal")).toBeHidden();
  expect(await web.paired()).toEqual([]);
  expect(await keptRecords(page)).toBe(0);
});

test("WSIGN-04 a pairing left unanswered ends at five minutes, and both sides say so @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await page.goto(web.address);
  const terminal = web.terminal(["web", "pair"]);
  const code = await shownCode(terminal, used);
  const answers = statusAnswers(page);
  await enterCode(page, code);
  await checkNumber(page);
  await terminal.shows("[> Cancel <]");

  // A millisecond before the five minutes are over the browser still waits:
  // whatever it asked as the time passed, it was answered at that moment.
  await clocks.advance(5 * MINUTE - 1);
  await expect.poll(() => answers.results.length).toBeGreaterThan(0);
  expect(answers.results.every((result) => result === "waiting")).toBe(true);
  await expect(page.locator("#pairing-said")).toHaveText("Waiting for approval");
  expect(await terminal.screen()).toContain("[> Cancel <]");

  await clocks.advance(1);
  await terminal.shows("climon2: error:");
  expect(await terminal.screen()).toMatch(/ran out|no browser was paired/);
  expect(await terminal.exit()).toBe(125);
  await answered(clocks, answers, "unanswered");
  await expect(page.locator("#pairing-said")).toHaveText(
    /^The time to approve this browser ran out/,
  );
  expect(await web.paired()).toEqual([]);

  // The code is worth nothing now.
  await enterCode(page, code);
  await expect(page.locator("#pairing-said")).toHaveText(/^That code was not accepted\./);
});

test("WSIGN-03 a paired browser keeps a signing key it cannot export, and nothing else @all", async ({
  page,
  context,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);

  const kept = await page.evaluate(async () => {
    const done = <T>(request: IDBRequest<T>) =>
      new Promise<T>((resolve, reject) => {
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
    const names = (await indexedDB.databases()).map(({ name }) => name as string);
    const database = await done(indexedDB.open(names[0]));
    const stores = [...database.objectStoreNames];
    const store = database.transaction(stores[0]).objectStore(stores[0]);
    const records = await done(store.getAll());
    database.close();
    const { privateKey, publicKey } = records[0] as CryptoKeyPair;

    // What the browser says when it is asked for the key in each form.
    const exported: Record<string, string> = {};
    for (const format of ["pkcs8", "jwk", "raw", "spki"] as const) {
      exported[format] = await crypto.subtle.exportKey(format, privateKey).then(
        () => "exported",
        (error) => error.name,
      );
    }
    // It signs, and its public half checks the signature.
    const raw = await crypto.subtle.exportKey("raw", publicKey);
    const curve = { name: "ECDSA", namedCurve: "P-256" };
    const hash = { name: "ECDSA", hash: "SHA-256" };
    const signed = new TextEncoder().encode("a message");
    const signature = await crypto.subtle.sign(hash, privateKey, signed);
    const verifying = await crypto.subtle.importKey("raw", raw, curve, false, ["verify"]);
    return {
      names,
      stores,
      records: records.length,
      members: Object.keys(records[0]).sort(),
      private: {
        type: privateKey.type,
        algorithm: privateKey.algorithm,
        extractable: privateKey.extractable,
        usages: privateKey.usages,
      },
      public: { type: publicKey.type, algorithm: publicKey.algorithm, usages: publicKey.usages },
      exported,
      signature: signature.byteLength,
      checks: await crypto.subtle.verify(hash, verifying, signature, signed),
      raw: btoa(String.fromCharCode(...new Uint8Array(raw))),
      elsewhere: [localStorage.length, sessionStorage.length, (await caches.keys()).length],
    };
  });
  const curve = { name: "ECDSA", namedCurve: "P-256" };
  expect(kept.names.length).toBe(1);
  expect(kept.stores.length).toBe(1);
  expect(kept.records).toBe(1);
  expect(kept.members).toEqual(["privateKey", "publicKey"]);
  expect(kept.private).toEqual({
    type: "private",
    algorithm: curve,
    extractable: false,
    usages: ["sign"],
  });
  expect(kept.public).toEqual({ type: "public", algorithm: curve, usages: [] });
  for (const format of ["pkcs8", "jwk", "raw", "spki"]) {
    expect(kept.exported[format], format).not.toBe("exported");
  }
  expect(kept.signature).toBe(64);
  expect(kept.checks).toBe(true);
  expect(kept.elsewhere).toEqual([0, 0, 0]);
  expect(await context.cookies()).toEqual([]);

  // The web monitor's file holds the public key, and nothing secret.
  const browsers = await web.paired();
  expect(browsers.length).toBe(1);
  expect(Object.keys(browsers[0]).sort()).toEqual(["address", "key", "name", "paired", "shown", "used"]);
  const key = kept.raw.replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
  expect(browsers[0].key).toBe(key);

  // The kept key signs the browser in again, with no code.
  await page.reload();
  await signedIn(page);
});
