// The two blanket checks that the harness makes after every Page scenario,
// whatever it was about (spec #1300, Testing Decisions; the acceptance
// documents, "Blanket checks"):
//
// - Secrets and session text. Nothing the run used is in a log, in a file
//   of the climon2 home that is not meant to hold it, in what the web
//   monitor printed, or in the browser's storage.
// - One origin. No request left the page for any address but the web
//   monitor's, and the web monitor contacted nothing outside the machine.
//
// The searching and the web monitor's own contacts are checked by the
// program `climon2-blanket`, which is the Web layer's check in Rust
// (`climon2_test_term::blanket::web`): it is written once. What only a
// browser can tell is read here: its requests and its storage.
import { execFile } from "node:child_process";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { BrowserContext, Page } from "@playwright/test";
import type { WebMonitor } from "./web-monitor";

/** A thing the run used, as `climon2-blanket search` reads it. */
interface UsedThing {
  kind: "pairing_code" | "key" | "session_text";
  value: string;
}

/**
 * Every secret and piece of session text a scenario used. The harness's
 * helpers record them as they learn them, and a test records what it makes
 * up itself.
 */
export class Used {
  private readonly things: UsedThing[] = [];

  /** A pairing code, as shown (`ABCD EFGH`) or as typed. */
  pairingCode(code: string): void {
    this.things.push({ kind: "pairing_code", value: code });
  }

  /** A private key or a session key, in hexadecimal. */
  key(hex: string): void {
    this.things.push({ kind: "key", value: hex });
  }

  /**
   * Session text: a session's name, title or note, what it shows, or what
   * is typed into it or copied from it. At least four bytes, or it would be
   * found in words that have nothing to do with it.
   */
  sessionText(text: string): void {
    this.things.push({ kind: "session_text", value: text });
  }

  /** All of them, as the file that the search reads. */
  listed(): string {
    return JSON.stringify(this.things);
  }
}

/** The schemes of an address that is inside the page itself. */
const OF_THE_PAGE = ["data:", "blob:", "about:"];

/**
 * Which of `addresses` are not of the web monitor at `hosts`, each a host
 * with its port. A request to one of them left the page for elsewhere.
 * `secure` are those of `hosts` that a transport serves over HTTPS: only
 * there is a request over HTTPS, or a socket over it, the web monitor's.
 */
export function elsewhere(
  addresses: readonly string[],
  hosts: readonly string[],
  secure: readonly string[] = [],
): string[] {
  return addresses.filter((address) => {
    const { protocol, host } = new URL(address);
    if (OF_THE_PAGE.includes(protocol)) {
      return false;
    }
    const plain = ["http:", "ws:"].includes(protocol) && hosts.includes(host);
    return !(plain || (["https:", "wss:"].includes(protocol) && secure.includes(host)));
  });
}

/** Every address that a page of one browser context asked for. */
export class Requests {
  private readonly addresses: string[] = [];

  /** Starts to listen to `context`: its requests and its sockets. */
  constructor(context: BrowserContext) {
    const watch = (page: Page) => {
      page.on("websocket", (socket) => this.addresses.push(socket.url()));
    };
    context.on("request", (request) => this.addresses.push(request.url()));
    context.on("page", watch);
    context.pages().forEach(watch);
  }

  /** The addresses asked for so far, in order. */
  asked(): readonly string[] {
    return this.addresses;
  }
}

/**
 * Everything the page's origin has stored that this page can read, as
 * text: local and session storage, every database and every cache. A
 * stored key that cannot be read out has no text.
 */
async function storedIn(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const found: string[] = [];
    const blobs: Blob[] = [];
    const seen = new Set<object>();
    const take = (value: unknown) => {
      if (value === null || value === undefined) {
        return;
      }
      if (value instanceof Blob) {
        blobs.push(value);
      } else if (value instanceof ArrayBuffer || ArrayBuffer.isView(value)) {
        const bytes =
          value instanceof ArrayBuffer
            ? new Uint8Array(value)
            : new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
        found.push(new TextDecoder().decode(bytes));
        found.push(Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join(""));
      } else if (value instanceof Date) {
        found.push(value.toISOString());
      } else if (value instanceof Map) {
        take([...value.entries()]);
      } else if (value instanceof Set) {
        take([...value.values()]);
      } else if (typeof value === "object") {
        if (!seen.has(value)) {
          seen.add(value);
          for (const [name, held] of Object.entries(value)) {
            found.push(name);
            take(held);
          }
        }
      } else {
        found.push(String(value));
      }
    };
    const done = <T>(request: IDBRequest<T>) =>
      new Promise<T>((resolve, reject) => {
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });

    for (const storage of [localStorage, sessionStorage]) {
      for (let at = 0; at < storage.length; at += 1) {
        const name = storage.key(at) as string;
        found.push(name, storage.getItem(name) as string);
      }
    }
    for (const { name } of await indexedDB.databases()) {
      const database = await done(indexedDB.open(name as string));
      found.push(database.name);
      for (const store of database.objectStoreNames) {
        found.push(store);
        const kept = database.transaction(store).objectStore(store);
        const [keys, values] = await Promise.all([done(kept.getAllKeys()), done(kept.getAll())]);
        take(keys);
        take(values);
      }
      database.close();
    }
    // A page that the browser gives no secure context has no caches.
    for (const name of "caches" in globalThis ? await caches.keys() : []) {
      found.push(name);
      const cache = await caches.open(name);
      for (const request of await cache.keys()) {
        found.push(request.url);
        const answer = await cache.match(request);
        found.push((await answer?.text()) ?? "");
      }
    }
    for (const blob of blobs) {
      found.push(await blob.text());
    }
    return found;
  });
}

/**
 * Everything that the browser has stored for the pages of `context`, as
 * text: its cookies, and what each open page can read of its origin's
 * storage. Where none of them is of the web monitor's origin, as when the
 * test's page has gone elsewhere, and `web` runs, the harness opens one at an
 * address of `web` with no document, which reads that origin's storage. It
 * opens none otherwise: every page of an origin reads the same storage, and
 * each load is one more that WebKit may hang in (#2166).
 */
export async function stored(context: BrowserContext, web: WebMonitor): Promise<string[]> {
  const found: string[] = [];
  const pages = context.pages().filter((page) => /^https?:/.test(page.url()));
  const { origin } = new URL(web.address);
  if (web.runs() && !pages.some((page) => new URL(page.url()).origin === origin)) {
    const reader = await context.newPage();
    await reader.goto(`${web.address}blanket-check`);
    pages.push(reader);
  }
  for (const page of pages) {
    found.push(...(await storedIn(page)));
  }
  for (const cookie of await context.cookies()) {
    found.push(cookie.name, cookie.value);
  }
  return found;
}

/**
 * Runs `climon2-blanket` with `args`: nothing when the check passes, and
 * what it found when it fails.
 */
function checked(args: string[]): Promise<string | undefined> {
  const program = process.env.CLIMON2_PAGE_BLANKET;
  if (!program) {
    throw new Error("CLIMON2_PAGE_BLANKET is not set: run these tests with cargo xtask page-tests");
  }
  return new Promise((resolve, reject) => {
    execFile(program, args, (error, _, said) => {
      if (!error) {
        resolve(undefined);
      } else if (error.code === 1) {
        resolve(said.trim());
      } else {
        reject(new Error(`climon2-blanket ${args[0]} failed: ${error.message}`));
      }
    });
  });
}

/**
 * What of `used`, and of the secrets that the home of `web` holds, is in
 * that home where it may not be, or in one of `held`: each a place, in
 * words, and the file that is all of it. Nothing, when all is well.
 */
export async function leaked(
  web: WebMonitor,
  used: Used,
  held: readonly (readonly [place: string, file: string])[],
): Promise<string | undefined> {
  const listed = join(web.folder, "blanket-used.json");
  await writeFile(listed, used.listed());
  return checked(["search", web.home, listed, ...held.flat()]);
}

/**
 * The blanket checks at a scenario's end: stops `web`, and returns each
 * thing that is where it may not be, in words. Nothing, when all is well.
 * `sites` are the hosts of the hostile sites that the scenario sent its
 * browser to on purpose, whose requests are their own.
 */
export async function found(
  context: BrowserContext,
  web: WebMonitor,
  used: Used,
  requests: Requests,
  sites: readonly string[] = [],
): Promise<string[]> {
  // One fault for each other origin, with the first address asked of it.
  const origins = new Map<string, string>();
  const own = [...web.hosts, ...sites];
  for (const address of elsewhere(requests.asked(), own, web.publicHosts).reverse()) {
    origins.set(new URL(address).origin, address);
  }
  const faults = [...origins.values()].map((address) => `a request left the page for ${address}`);
  const storage = await stored(context, web);
  const contacts = web.runs() ? await checked(["contacts", `${web.pid}`]) : undefined;
  await web.stop();

  const files = {
    printed: join(web.folder, "blanket-printed"),
    storage: join(web.folder, "blanket-storage"),
  };
  await writeFile(files.printed, web.printed());
  await writeFile(files.storage, storage.join("\n"));
  const searched = await leaked(web, used, [
    ["the web monitor's terminal output", files.printed],
    ["the browser's storage", files.storage],
  ]);
  return [...faults, contacts, searched].filter((fault) => fault !== undefined);
}
