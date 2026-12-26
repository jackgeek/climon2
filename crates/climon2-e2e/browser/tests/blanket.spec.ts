// The two blanket checks that end every Page scenario (#1335): each test
// here leaves a secret, a stored value or a request to another address
// where a check must find it, and passes only when the scenario's ending
// fails with exactly that. `planted` says what the ending must find; with
// `test`, as every scenario is written, the same ending fails the test.
import { appendFile, readdir } from "node:fs/promises";
import { type Server, createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import { elsewhere, stored as read } from "../blanket";
import { expect, planted, test } from "../harness";

test("a scenario that leaves nothing behind ends well @all", async ({ page, web, used }) => {
  used.pairingCode("K7QM 2XHD");
  used.sessionText("Quillfeather");
  await page.goto(web.address);
  await page.evaluate(() => {
    localStorage.setItem("shown", "nothing of a session");
  });
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
});

const logged = planted("a pairing code the run used is in ");
logged("a secret in the web monitor's log fails the scenario", async ({ page, web, used }) => {
  used.pairingCode("K7QM 2XHD");
  await page.goto(web.address);
  const folder = join(web.home, "logs", "general");
  const [log] = await readdir(folder);
  await appendFile(join(folder, log), "2030-01-01T12:00:00Z INFO pairing code k7qm2xhd entered\n");
});

/** Stores `text` in the page's origin by the way named `store`. */
type Store = (text: string) => void | Promise<void>;

const STORES: [string, Store][] = [
  ["local storage", (text) => localStorage.setItem("recent", text)],
  ["session storage", (text) => sessionStorage.setItem(text, "1")],
  ["a cookie", (text) => void (document.cookie = `shown=${text}`)],
  [
    "a database",
    (text) =>
      new Promise((resolve, reject) => {
        const opening = indexedDB.open("kept");
        opening.onupgradeneeded = () => opening.result.createObjectStore("sessions");
        opening.onerror = () => reject(opening.error);
        opening.onsuccess = () => {
          const writing = opening.result.transaction("sessions", "readwrite");
          const value = { rows: [{ shown: new TextEncoder().encode(text) }] };
          writing.objectStore("sessions").put(value, 1);
          writing.oncomplete = () => resolve();
          writing.onerror = () => reject(writing.error);
        };
      }),
  ],
  [
    "a cache",
    async (text) => {
      const cache = await caches.open("pages");
      await cache.put("/kept", new Response(text));
    },
  ],
];

const kept = planted("session text the run used is in the browser's storage");
for (const [name, store] of STORES) {
  kept(`session text in ${name} fails the scenario @all`, async ({ page, web, used }) => {
    used.sessionText("Marrowfield");
    await page.goto(web.address);
    await page.evaluate(store, "Marrowfield");
  });
}

const stored = planted("a pairing code the run used is in the browser's storage");
stored("a secret stored by a page that then left fails the scenario @all", async ({ page, web, used }) => {
  used.pairingCode("W3RT 9PLK");
  await page.goto(web.address);
  await page.evaluate(() => localStorage.setItem("code", "w3rt-9plk"));
  await page.goto("about:blank");
});

stored("a secret stored by a page that was then closed fails the scenario @all", async ({ page, web, used }) => {
  used.pairingCode("W3RT 9PLK");
  await page.goto(web.address);
  await page.evaluate(() => localStorage.setItem("code", "w3rt-9plk"));
  await page.close();
});

test("the storage is read with no page of the harness's own where the scenario's can read it @all", async ({ page, context, web }) => {
  await page.goto(web.address);
  await page.evaluate(() => localStorage.setItem("shown", "nothing of a session"));
  const opened: string[] = [];
  context.on("page", () => opened.push("a page"));
  expect(await read(context, web)).toContain("nothing of a session");
  expect(opened).toEqual([]);
  await page.goto("about:blank");
  expect(await read(context, web)).toContain("nothing of a session");
  expect(opened).toEqual(["a page"]);
});

/** Another address on this machine, which answers every request. */
async function other(): Promise<Server> {
  const server = createServer((_, answer) => answer.end("elsewhere"));
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  return server;
}

const left = planted("a request left the page for http://127.0.0.1:");
left("a request to another address fails the scenario @all", async ({ page, web }) => {
  const server = await other();
  const { port } = server.address() as AddressInfo;
  await page.goto(web.address);
  const opened = page.waitForEvent("popup");
  await page.evaluate((address) => void window.open(address), `http://127.0.0.1:${port}/away`);
  await expect((await opened).locator("body")).toHaveText("elsewhere");
  await new Promise((resolve) => server.close(resolve));
});

test("only the web monitor's addresses are its own", () => {
  const hosts = ["localhost:7280", "127.0.0.1:7280", "[::1]:7280"];
  const own = [
    "http://localhost:7280/",
    "http://127.0.0.1:7280/main.js?build=1",
    "http://[::1]:7280/",
    "ws://localhost:7280/socket",
    "data:image/png;base64,AAAA",
    "blob:http://localhost:7280/0b1c",
    "about:blank",
  ];
  expect(elsewhere(own, hosts)).toEqual([]);
  const others = [
    "http://localhost:7281/",
    "http://localhost/",
    "https://localhost:7280/",
    "wss://localhost:7280/socket",
    "http://example.com:7280/",
    "http://localhost.example.com:7280/",
    "ws://192.0.2.1:7280/socket",
    "ftp://localhost:7280/",
  ];
  expect(elsewhere([...own, ...others], hosts)).toEqual(others);

  // A public address is the web monitor's over HTTPS too, and no other host is.
  const listed = [...hosts, "front.example:8443"];
  const secure = ["https://front.example:8443/", "wss://front.example:8443/socket"];
  expect(elsewhere(secure, listed)).toEqual(secure);
  expect(elsewhere([...own, ...secure], listed, ["front.example:8443"])).toEqual([]);
  const insecure = ["https://front.example/", "wss://front.example:8444/socket", ...others];
  expect(elsewhere(insecure, listed, ["front.example:8443"])).toEqual(insecure);
});
