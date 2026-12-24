// Bun has no IndexedDB, so these tests give the store one that knows only
// what the store may use, and that answers as a browser's does: later, by
// calling what the store left on the request.
import { expect, test } from "bun:test";
import { drop, keep, kept } from "../src/store";

type Handler = (() => void) | null;

class Request {
  onsuccess: Handler = null;
  onerror: Handler = null;
  onupgradeneeded: Handler = null;
  result: unknown = undefined;
  error: unknown = null;
}

class Transaction {
  oncomplete: Handler = null;
  onerror: Handler = null;
  onabort: Handler = null;
  error: unknown = null;
}

/** One origin's databases, and what was done with them. */
class Databases {
  /** Each database by its name: its object stores by theirs. */
  readonly held = new Map<string, Map<string, Map<string, unknown>>>();
  /** How many databases are open. */
  open_ = 0;
  /** What fails from now on: an `open`, a `get`, or the write of a `put` or a `delete`. */
  fails: "open" | "get" | "write" | null = null;
  readonly noted: string[] = [];

  readonly factory = { open: (name: string, version?: number) => this.open(name, version) };

  private later(act: () => void) {
    queueMicrotask(act);
  }

  private open(name: string, version?: number): Request {
    this.noted.push(`open ${name} ${version}`);
    const request = new Request();
    this.later(() => {
      if (this.fails === "open") {
        request.error = new Error("no database");
        request.onerror?.();
        return;
      }
      const isNew = !this.held.has(name);
      const stores = this.held.get(name) ?? new Map<string, Map<string, unknown>>();
      this.held.set(name, stores);
      this.open_ += 1;
      request.result = {
        createObjectStore: (store: string) => {
          this.noted.push(`create ${store}`);
          stores.set(store, new Map());
        },
        transaction: (store: string, mode?: string) => this.transaction(stores, store, mode),
        close: () => {
          this.open_ -= 1;
        },
      };
      if (isNew) {
        request.onupgradeneeded?.();
      }
      request.onsuccess?.();
    });
    return request;
  }

  private transaction(stores: Map<string, Map<string, unknown>>, name: string, mode?: string) {
    const records = stores.get(name);
    if (!records) {
      throw new Error(`no object store ${name}`);
    }
    this.noted.push(`transaction ${name} ${mode}`);
    const transaction = new Transaction();
    const objectStore = () => ({
      get: (key: string) => {
        const request = new Request();
        this.later(() => {
          if (this.fails === "get") {
            request.error = new Error("not read");
            request.onerror?.();
          } else {
            request.result = records.get(key);
            request.onsuccess?.();
          }
        });
        return request;
      },
      put: (value: unknown, key: string) => {
        if (mode !== "readwrite") {
          throw new Error("the transaction only reads");
        }
        // The request succeeds at once; what it wrote is there, or is not,
        // only when the transaction ends.
        this.later(() =>
          this.later(() => {
            if (this.fails === "write") {
              transaction.error = new Error("not written");
              transaction.onabort?.();
            } else {
              records.set(key, value);
              transaction.oncomplete?.();
            }
          }),
        );
        return new Request();
      },
      delete: (key: string) => {
        if (mode !== "readwrite") {
          throw new Error("the transaction only reads");
        }
        this.noted.push(`delete ${key}`);
        // As a `put`: the record is gone, or is not, when the transaction ends.
        this.later(() =>
          this.later(() => {
            if (this.fails === "write") {
              transaction.error = new Error("not written");
              transaction.onabort?.();
            } else {
              records.delete(key);
              transaction.oncomplete?.();
            }
          }),
        );
        return new Request();
      },
    });
    return Object.assign(transaction, { objectStore });
  }
}

function databases(): { all: Databases; factory: IDBFactory } {
  const all = new Databases();
  return { all, factory: all.factory as unknown as IDBFactory };
}

const PAIR = { privateKey: { is: "private" }, publicKey: { is: "public" } };
const pair = PAIR as unknown as CryptoKeyPair;

test("a browser that kept no key has none", async () => {
  const { all, factory } = databases();
  expect(await kept(factory)).toBeUndefined();
  expect(all.noted).toEqual(["open climon2 1", "create credential", "transaction credential readonly"]);
  expect(all.open_).toBe(0);
});

test("the key that was kept is the one found later, and nothing else is kept", async () => {
  const { all, factory } = databases();
  await keep(factory, pair);
  expect(all.open_).toBe(0);
  expect(await kept(factory)).toBe(pair);
  expect(all.open_).toBe(0);
  expect([...all.held.keys()]).toEqual(["climon2"]);
  const stores = all.held.get("climon2") as Map<string, Map<string, unknown>>;
  expect([...stores.keys()]).toEqual(["credential"]);
  expect([...(stores.get("credential") as Map<string, unknown>).entries()]).toEqual([
    ["key", pair],
  ]);
  // The store was made once.
  expect(all.noted.filter((note) => note.startsWith("create"))).toEqual(["create credential"]);
  expect(all.noted).toContain("transaction credential readwrite");
});

test("a newer key takes the place of the one kept", async () => {
  const { all, factory } = databases();
  const newer = { ...PAIR } as unknown as CryptoKeyPair;
  await keep(factory, pair);
  await keep(factory, newer);
  expect(await kept(factory)).toBe(newer);
  expect(all.held.get("climon2")?.get("credential")?.size).toBe(1);
});

test("a key is kept only once it is written", async () => {
  const { all, factory } = databases();
  let done = false;
  const keeping = keep(factory, pair).then(() => {
    done = true;
  });
  // The database opens, and the request to put the key is made.
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
  expect(all.noted).toContain("transaction credential readwrite");
  expect(done).toBe(false);
  await keeping;
  expect(done).toBe(true);
});

test("a browser that cannot keep or find a key says so, and leaves no database open", async () => {
  for (const fails of ["open", "write"] as const) {
    const { all, factory } = databases();
    all.fails = fails;
    expect(keep(factory, pair)).rejects.toThrow(fails === "open" ? "no database" : "not written");
    await Promise.allSettled([keep(factory, pair)]);
    expect(all.open_).toBe(0);
  }
  for (const fails of ["open", "get"] as const) {
    const { all, factory } = databases();
    all.fails = fails;
    expect(kept(factory)).rejects.toThrow(fails === "open" ? "no database" : "not read");
    await Promise.allSettled([kept(factory)]);
    expect(all.open_).toBe(0);
  }
});

test("WSIGN-13: a dropped key is gone once that returns, and the browser keeps none", async () => {
  const { all, factory } = databases();
  await keep(factory, pair);
  let done = false;
  const dropping = drop(factory).then(() => {
    done = true;
  });
  // The database opens, and the request to delete the key is made.
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
  expect(all.noted.slice(-2)).toEqual(["transaction credential readwrite", "delete key"]);
  expect(done).toBe(false);
  expect(all.held.get("climon2")?.get("credential")?.size).toBe(1);
  await dropping;
  expect(done).toBe(true);
  expect(all.held.get("climon2")?.get("credential")?.size).toBe(0);
  expect(all.open_).toBe(0);
  expect(await kept(factory)).toBeUndefined();
  // A key that is kept afterwards is kept as any is.
  await keep(factory, pair);
  expect(await kept(factory)).toBe(pair);
});

test("WSIGN-13: dropping the key of a browser that keeps none changes nothing", async () => {
  const { all, factory } = databases();
  await drop(factory);
  await drop(factory);
  expect(await kept(factory)).toBeUndefined();
  expect(all.open_).toBe(0);
});

test("WSIGN-13: a browser that cannot delete its key says so, and leaves no database open", async () => {
  for (const fails of ["open", "write"] as const) {
    const { all, factory } = databases();
    await keep(factory, pair);
    all.fails = fails;
    expect(drop(factory)).rejects.toThrow(fails === "open" ? "no database" : "not written");
    await Promise.allSettled([drop(factory)]);
    expect(all.open_).toBe(0);
    all.fails = null;
    expect(await kept(factory)).toBe(pair);
  }
});
