// A file of the page that is changed on its way to the browser (#1367,
// WREQ-14; resolution #1014, items 14 and 15): the document states the hash
// of its script and of its stylesheet, the browser refuses a file with any
// other bytes, and the page does not start. The document's own text says so
// and what to do.
//
// The web monitor is real, and so is every byte it sends. The transport
// stand-in changes one byte of one file on the way (transport.ts).
import type { Page } from "@playwright/test";
import { expect } from "../harness";
import { carried } from "../transport";

/** What `page` shows when a file of its own was refused, and what it did not do. */
async function didNotStart(page: Page, address: string, changed: RegExp): Promise<void> {
  const sockets: string[] = [];
  page.on("websocket", (socket) => sockets.push(socket.url()));
  const requests: string[] = [];
  page.on("request", (request) => requests.push(`${request.method()} ${request.url()}`));
  const errors: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") {
      errors.push(message.text());
    }
  });
  // The changed file arrives whole, with one byte that is not the web monitor's.
  const arrived = page.waitForResponse((response) => changed.test(response.url()));

  const response = await page.goto(address);
  expect(response?.status()).toBe(200);
  expect((await arrived).status()).toBe(200);

  // The browser refused it for its hash.
  await expect.poll(() => errors.filter((error) => /integrity/i.test(error))).not.toEqual([]);
  // The document's own text says that climon2 could not start, and what to do.
  await expect(
    page.getByRole("heading", { name: "climon2 could not start in this browser." }),
  ).toBeVisible();
  await expect(
    page.getByText("Clear this site's data in the browser's settings, then reload this page."),
  ).toBeVisible();
  for (const part of ["#pairing", "#out-of-date", "#not-secure", "#view"]) {
    await expect(page.locator(part)).toBeHidden();
  }

  // The page did nothing: it asked for its files and for nothing else.
  expect(sockets).toEqual([]);
  const origin = new URL(address).origin;
  for (const request of requests) {
    expect(request.startsWith(`GET ${origin}/`), request).toBe(true);
  }
  expect(await page.evaluate(async () => (await indexedDB.databases()).length)).toBe(0);
}

carried(".js")(
  "WREQ-14 a script changed on the way is refused, and the document says that climon2 could not start @all",
  async ({ page, transport }) => {
    await didNotStart(page, `${transport.address}/`, /\/assets\/main\.[0-9a-f]+\.js$/);
  },
);

carried(".css")(
  "WREQ-14 a stylesheet changed on the way is refused, and the document says that climon2 could not start @all",
  async ({ page, transport }) => {
    await didNotStart(page, `${transport.address}/`, /\/assets\/main\.[0-9a-f]+\.css$/);
  },
);
