// The link that a QR code of `c2 web pair` holds (#1354): the web
// monitor's address with the pairing code after a `#`. The page takes the
// code out of its address before it does anything else, and pairs with it
// as if it had been typed (WSIGN-05).
import { expect, test } from "../harness";
import { ASK_EVERY, approve, checkNumber, shownCode, signedIn } from "../pairing";

/** What the page did that reaches outside it, and its address at that moment. */
interface Reached {
  what: "address replaced" | "storage read" | "database opened" | "request sent";
  address: string;
}

declare global {
  interface Window {
    reached: Reached[];
  }
}

test("WSIGN-05 the code of a QR code's link leaves the address before anything else and pairs the browser", async ({
  page,
  context,
  web,
  clocks,
  used,
}) => {
  const terminal = web.terminal(["web", "pair"]);
  const shown = await shownCode(terminal, used);
  const code = shown.replace(" ", "");
  used.pairingCode(code);
  const holdsCode = (text: string) => text.toUpperCase().includes(code) || text.includes("pair=");

  // Every request of the browser, with the address it names as its referrer,
  // and every socket.
  const asked: string[] = [];
  const posted: string[] = [];
  context.on("request", (request) => {
    asked.push(request.url(), request.headers().referer ?? "");
    if (request.method() === "POST") {
      posted.push(new URL(request.url()).pathname);
    }
  });
  page.on("websocket", (socket) => asked.push(socket.url()));

  // What the page's own script sees of its address each time it reaches
  // outside itself, from before its first line runs.
  await page.addInitScript(() => {
    const reached: Reached[] = [];
    window.reached = reached;
    const noted = <A extends unknown[], R>(
      what: Reached["what"],
      owner: object,
      name: string,
    ): void => {
      const original = Reflect.get(owner, name) as (...args: A) => R;
      Reflect.set(owner, name, function (this: unknown, ...args: A): R {
        reached.push({ what, address: location.href });
        return original.apply(this, args);
      });
    };
    noted("address replaced", History.prototype, "replaceState");
    noted("storage read", Storage.prototype, "getItem");
    noted("database opened", IDBFactory.prototype, "open");
    noted("request sent", window, "fetch");
  });

  const link = `${web.address}#pair=${code}`;
  await page.goto(link);

  // The pairing goes on as if the code had been typed: nothing is typed
  // here, and the browser waits for approval with its check number.
  const number = await checkNumber(page);
  await expect(page).toHaveURL(web.address);
  expect(await page.evaluate(() => location.hash)).toBe("");

  // Taking the code out of the address was the first thing the page did,
  // and whatever it did afterwards, its address held no code.
  const reached = await page.evaluate(() => window.reached);
  expect(reached[0]).toEqual({ what: "address replaced", address: link });
  const later = reached.slice(1);
  expect(later.map(({ what }) => what)).toEqual(
    expect.arrayContaining(["storage read", "database opened", "request sent"]),
  );
  expect(later.filter(({ address }) => address !== web.address)).toEqual([]);

  await approve(terminal, number, "keys");
  await clocks.advance(ASK_EVERY);
  await signedIn(page);

  // The code is in no history entry: a reload, and a step away and back,
  // each find the address without it and enter nothing.
  await page.reload();
  await expect(page).toHaveURL(web.address);
  await signedIn(page);
  await page.goto("about:blank");
  await page.goBack();
  await expect(page).toHaveURL(web.address);
  await signedIn(page);
  expect(await page.evaluate(() => location.hash)).toBe("");
  expect(posted.filter((path) => path === "/pair")).toEqual(["/pair"]);

  // No request's address held the code, and none named an address with
  // it as the page it came from.
  expect(asked.length).toBeGreaterThan(0);
  expect(asked.filter(holdsCode)).toEqual([]);
});

test("WSIGN-05 a link whose code is not accepted leaves the address too, and the code can be typed", async ({
  page,
  web,
  used,
}) => {
  const terminal = web.terminal(["web", "pair"]);
  const shown = await shownCode(terminal, used);
  const reversed = [...shown.replace(" ", "")].reverse().join("");
  const wrong = reversed === shown.replace(" ", "") ? "23456789" : reversed;
  used.pairingCode(wrong);

  await page.goto(`${web.address}#pair=${wrong}`);
  await expect(page.locator("#pairing-said")).toHaveText(/^That code was not accepted\./);
  await expect(page).toHaveURL(web.address);
  await expect(page.locator("#pairing .box").first()).toBeFocused();

  // What is no pairing code is taken out of the address and not entered.
  await page.goto("about:blank");
  await page.goto(`${web.address}#pair=${shown.replace(" ", "-")}`);
  await expect(page.locator("#pairing .box").first()).toBeFocused();
  await expect(page).toHaveURL(web.address);
  await expect(page.locator("#pairing-said")).toHaveText("");
  expect(await terminal.screen()).not.toContain("Check number");
});
