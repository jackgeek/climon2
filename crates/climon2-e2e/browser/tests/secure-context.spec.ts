// A page opened where the browser gives it no secure context (#1353,
// WREQ-07): it does not run, and says why and what to do.
//
// The web monitor is real and lists a public address. The browser reaches
// it there over plain HTTP, through a transport that supplies no HTTPS
// (plain-transport.ts), so the page is the one that ships and the browser
// itself says that its context is not secure.
import { test as base, expect } from "../harness";
import { PlainTransport } from "../plain-transport";

/** The host name of the public address. No such name exists. */
const NAME = "climon2.example";

const test = base.extend<{ plain: PlainTransport }>({
  plain: async ({ web }, use) => {
    const plain = await PlainTransport.start(web.port);
    await use(plain);
    await plain.stop();
  },
  proxy: async ({ plain }, use) => {
    await use({ server: plain.address });
  },
});
test.use({ addresses: [`https://${NAME}`] });

/** The files of the page, which is all that such a page may ask for. */
const FILE = /^GET \/(assets\/[^?]+|manifest\.webmanifest)?$/;

test("WREQ-07 a page with no secure context does not run, and says why and what to do", async ({
  page,
  web,
  plain,
}) => {
  const sockets: string[] = [];
  page.on("websocket", (socket) => sockets.push(socket.url()));
  const requests: string[] = [];
  page.on("request", (request) => requests.push(`${request.method()} ${request.url()}`));

  const response = await page.goto(`http://${NAME}/`);

  // The web monitor's own page, where the browser says its context is not secure.
  expect(response?.status()).toBe(200);
  await expect(page.locator("html")).toHaveAttribute("data-build", /^[0-9a-f]{16}$/);
  expect(await page.evaluate(() => isSecureContext)).toBe(false);

  // It says why and what to do, and shows nothing else.
  await expect(
    page.getByRole("heading", { name: "climon2 cannot run at this address." }),
  ).toBeVisible();
  await expect(
    page.getByText(
      "The browser lets climon2 keep this browser's key only at a secure address, and this one is not.",
    ),
  ).toBeVisible();
  await expect(
    page.getByText(
      "Open climon2 at an address that begins with https://, or at http://localhost on the machine that serves it.",
    ),
  ).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(1);
  for (const part of ["#pairing", "#out-of-date", "#sessions", "#terminal"]) {
    await expect(page.locator(part)).toBeHidden();
  }
  await expect(page.getByText("could not start")).toHaveCount(0);

  // No key and nothing else is kept: the browser has no database of the page's.
  const kept = await page.evaluate(async () => ({
    databases: (await indexedDB.databases()).length,
    local: localStorage.length,
    session: sessionStorage.length,
  }));
  expect(kept).toEqual({ databases: 0, local: 0, session: 0 });

  // No socket and no pairing request: the page asked for its files alone,
  // by what the browser says and by what the transport was asked.
  expect(sockets).toEqual([]);
  expect(requests[0]).toBe(`GET http://${NAME}/`);
  for (const request of requests) {
    expect(request.replace(`http://${NAME}`, "")).toMatch(FILE);
  }
  expect(plain.asked[0]).toBe("GET /");
  for (const asked of plain.asked) {
    expect(asked).toMatch(FILE);
  }
  expect(await web.paired()).toEqual([]);
});

test("WREQ-07, WSIGN-05 a page with no secure context leaves a link's code alone and enters nothing", async ({
  page,
  web,
  plain,
}) => {
  const requests: string[] = [];
  page.on("request", (request) => requests.push(`${request.method()} ${request.url()}`));
  await page.addInitScript(() => {
    const replace = History.prototype.replaceState;
    History.prototype.replaceState = function (...given) {
      document.documentElement.dataset.replaced = "yes";
      return replace.apply(this, given);
    };
  });

  // The address of a QR code's link, with eight characters where its code goes.
  const link = `http://${NAME}/#pair=7KQ2M4XP`;
  await page.goto(link);

  await expect(
    page.getByRole("heading", { name: "climon2 cannot run at this address." }),
  ).toBeVisible();
  expect(await page.evaluate(() => isSecureContext)).toBe(false);

  // The page changed nothing: its address is as it was opened, and it
  // never asked the browser to replace it.
  await expect(page).toHaveURL(link);
  expect(await page.evaluate(() => location.hash)).toBe("#pair=7KQ2M4XP");
  await expect(page.locator("html")).not.toHaveAttribute("data-replaced");
  await expect(page.locator("#pairing")).toBeHidden();

  // It entered nothing: the page asked for its files alone.
  for (const asked of plain.asked) {
    expect(asked).toMatch(FILE);
  }
  expect(requests.filter((request) => !request.startsWith("GET "))).toEqual([]);
  expect(await web.paired()).toEqual([]);
});
