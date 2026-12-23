import { expect, test } from "bun:test";
import { type Registration, forget, next, own, removed, unregistered } from "../src/foreign";

const ADDRESS = "http://localhost:7280";

/** What was done to the browser, in order. */
type Did = string[];

/**
 * A registration at `scope` whose workers run `scripts`: the one that is
 * being installed, the one that waits and the one that is active, each
 * `null` where there is none. It records in `did` when it is unregistered.
 */
function registration(
  scope: string,
  scripts: (string | null)[],
  did: Did = [],
  unregister: () => Promise<boolean> = async () => true,
): Registration {
  const [installing, waiting, active] = scripts.map((script) =>
    script === null ? null : { scriptURL: script },
  );
  return {
    scope,
    installing,
    waiting,
    active,
    unregister() {
      did.push(`unregister ${scope}`);
      return unregister();
    },
  };
}

/** A tab's session storage that nothing may touch. */
const none = (): never => {
  throw new Error("the storage was touched");
};

/** A tab's session storage, which holds `held`. */
function tab(held: Map<string, string> = new Map()) {
  return {
    held,
    storage: () => ({
      getItem: (name: string) => held.get(name) ?? null,
      setItem: (name: string, value: string) => void held.set(name, value),
      removeItem: (name: string) => void held.delete(name),
    }),
  };
}

/** The web monitor's own registration, with its worker active. */
const OWN = () => [null, null, `${ADDRESS}/notify/worker.js`];

/** A page cache that holds `names`, and records in `did` what is deleted. */
function caches(names: string[], did: Did, remove: () => Promise<boolean> = async () => true) {
  return {
    keys: async () => names,
    delete(name: string) {
      did.push(`delete ${name}`);
      return remove();
    },
  };
}

test("only a registration at the web monitor's own scope and script is its own", () => {
  const is = (scope: string, scripts: (string | null)[]) =>
    own(registration(scope, scripts), ADDRESS);
  expect(is(`${ADDRESS}/notify/`, OWN())).toBe(true);
  // While a new build's worker takes the place of the old one.
  const script = `${ADDRESS}/notify/worker.js`;
  expect(is(`${ADDRESS}/notify/`, [script, null, script])).toBe(true);
  expect(is(`${ADDRESS}/notify/`, [null, script, null])).toBe(true);

  // Another scope, whatever script it runs.
  for (const scope of [
    `${ADDRESS}/`,
    `${ADDRESS}/notify`,
    `${ADDRESS}/notify/deeper/`,
    `${ADDRESS}/Notify/`,
    `${ADDRESS}0/notify/`,
    "http://localhost/notify/",
    "/notify/",
  ]) {
    expect(is(scope, OWN())).toBe(false);
  }
  // Another script at the own scope, in any of the three places.
  for (const other of [
    `${ADDRESS}/notify/other.js`,
    `${ADDRESS}/notify/worker.js?v=2`,
    `${ADDRESS}/worker.js`,
    "/notify/worker.js",
  ]) {
    expect(is(`${ADDRESS}/notify/`, [null, null, other])).toBe(false);
    expect(is(`${ADDRESS}/notify/`, [other, null, script])).toBe(false);
    expect(is(`${ADDRESS}/notify/`, [null, other, script])).toBe(false);
  }
});

test("every worker but the web monitor's own is unregistered, and the page cache is emptied", async () => {
  const did: Did = [];
  await removed({
    address: ADDRESS,
    storage: none,
    workers: {
      controller: null,
      getRegistrations: async () => [
        registration(`${ADDRESS}/`, [null, null, `${ADDRESS}/sw.js`], did),
        registration(`${ADDRESS}/notify/`, OWN(), did),
        registration(`${ADDRESS}/notify/`, [null, null, `${ADDRESS}/notify/other.js`], did),
        registration(`${ADDRESS}/deep/`, [`${ADDRESS}/notify/worker.js`, null, null], did),
      ],
    },
    caches: caches(["left", "another"], did),
  });
  expect(did.sort()).toEqual([
    "delete another",
    "delete left",
    `unregister ${ADDRESS}/`,
    `unregister ${ADDRESS}/deep/`,
    `unregister ${ADDRESS}/notify/`,
  ]);
});

test("it is over only when every worker is unregistered and every cache is deleted", async () => {
  for (const held of ["worker", "cache"]) {
    let release = (_: boolean) => {};
    const waits = () => new Promise<boolean>((resolve) => (release = resolve));
    const at = async () => true;
    let over = false;
    const removal = removed({
      address: ADDRESS,
      storage: none,
      workers: {
        controller: null,
        getRegistrations: async () => [
          registration(`${ADDRESS}/`, [null, null, null], [], held === "worker" ? waits : at),
        ],
      },
      caches: caches(["left"], [], held === "cache" ? waits : at),
    }).then(() => {
      over = true;
    });
    // Everything else that the removal can do without it has been done.
    for (let turn = 0; turn < 20; turn += 1) {
      await Promise.resolve();
    }
    expect(over).toBe(false);
    release(true);
    await removal;
    expect(over).toBe(true);
  }
});

test("a browser with no workers or no page cache has nothing of them to remove", async () => {
  const did: Did = [];
  await removed({ address: ADDRESS, workers: undefined, caches: caches(["left"], did), storage: none });
  expect(did).toEqual(["delete left"]);
  did.length = 0;
  await removed({
    address: ADDRESS,
    storage: none,
    workers: {
      controller: null,
      getRegistrations: async () => [registration(`${ADDRESS}/`, [null, null, null], did)],
    },
    caches: undefined,
  });
  expect(did).toEqual([`unregister ${ADDRESS}/`]);
  await removed({ address: ADDRESS, workers: undefined, caches: undefined, storage: none });
});

test("what the browser refuses to remove does not keep the rest, and the page goes on", async () => {
  const refuses = () => Promise.reject(new Error("refused"));
  const did: Did = [];
  // The browser lists neither: there is nothing to remove.
  await removed({
    address: ADDRESS,
    storage: none,
    workers: {
      controller: null, getRegistrations: refuses },
    caches: {
      keys: refuses,
      async delete(name: string) {
        did.push(`delete ${name}`);
        return true;
      },
    },
  });
  expect(did).toEqual([]);
  // It lists no workers: the caches go all the same, and the other way round.
  await removed({
    address: ADDRESS,
    storage: none,
    workers: {
      controller: null, getRegistrations: refuses },
    caches: caches(["left"], did),
  });
  expect(did).toEqual(["delete left"]);
  did.length = 0;
  await removed({
    address: ADDRESS,
    storage: none,
    workers: {
      controller: null,
      getRegistrations: async () => [registration(`${ADDRESS}/`, [null, null, null], did)],
    },
    caches: { keys: refuses, delete: refuses },
  });
  expect(did).toEqual([`unregister ${ADDRESS}/`]);
  // One that cannot be removed does not keep the next.
  did.length = 0;
  await removed({
    address: ADDRESS,
    storage: none,
    workers: {
      controller: null,
      getRegistrations: async () => [
        registration(`${ADDRESS}/a/`, [null, null, null], did, refuses),
        registration(`${ADDRESS}/b/`, [null, null, null], did),
      ],
    },
    caches: caches(["first", "second"], did, refuses),
  });
  expect(did.sort()).toEqual([
    "delete first",
    "delete second",
    `unregister ${ADDRESS}/a/`,
    `unregister ${ADDRESS}/b/`,
  ]);
});

const FOREIGN = `${ADDRESS}/sw.js`;

test("a page that no worker controls starts, whatever became of the workers", () => {
  expect(next(null, [], false)).toBe("start");
  expect(next(null, [{ script: FOREIGN, gone: false }], true)).toBe("start");
  expect(next(null, [{ script: undefined, gone: false }], false)).toBe("start");
});

test("a controlled page reloads only when the browser removed the registration of its worker", () => {
  const controller = { scriptURL: FOREIGN };
  const other = `${ADDRESS}/other.js`;
  expect(next(controller, [{ script: FOREIGN, gone: true }], false)).toBe("reload");
  // What became of another worker's registration does not matter.
  expect(
    next(
      controller,
      [
        { script: other, gone: false },
        { script: FOREIGN, gone: true },
        { script: undefined, gone: false },
      ],
      false,
    ),
  ).toBe("reload");

  // The browser did not remove it.
  expect(next(controller, [{ script: FOREIGN, gone: false }], false)).toBe("stop");
  // Nor one of two that run the worker's script.
  expect(
    next(
      controller,
      [
        { script: FOREIGN, gone: true },
        { script: FOREIGN, gone: false },
      ],
      false,
    ),
  ).toBe("stop");
  // The browser listed no registration of it: it did not say it was removed.
  expect(next(controller, [], false)).toBe("stop");
  expect(next(controller, [{ script: other, gone: true }], false)).toBe("stop");
  // The web monitor's own worker is no exception: it controls no page.
  const own = { scriptURL: `${ADDRESS}/notify/worker.js` };
  expect(next(own, [{ script: FOREIGN, gone: true }], false)).toBe("stop");
});

test("a page that is controlled after it reloaded for this stops: it reloads once", () => {
  const controller = { scriptURL: FOREIGN };
  expect(next(controller, [{ script: FOREIGN, gone: true }], true)).toBe("stop");
  expect(next(controller, [{ script: FOREIGN, gone: false }], true)).toBe("stop");
});

/** A foreign registration whose active worker runs `FOREIGN`. */
const foreign = (unregister?: () => Promise<boolean>) =>
  registration(`${ADDRESS}/`, [null, null, FOREIGN], [], unregister);

/** What the removal says of a browser with `registrations`, in a tab. */
const said = (
  registrations: Registration[],
  storage: Parameters<typeof removed>[0]["storage"] = tab().storage,
  controller: { scriptURL: string } | null = { scriptURL: FOREIGN },
) =>
  removed({
    address: ADDRESS,
    storage,
    workers: { controller, getRegistrations: async () => registrations },
    caches: undefined,
  });

test("the removal says what the page does next, from what the browser said of each worker", async () => {
  const refuses = () => Promise.reject(new Error("refused"));
  expect(await said([foreign()])).toBe("reload");
  // The browser said no, or refused.
  expect(await said([foreign(async () => false)])).toBe("stop");
  expect(await said([foreign(refuses)])).toBe("stop");
  // The controlling worker is its registration's active one, not one
  // that is being installed or waits.
  expect(await said([registration(`${ADDRESS}/`, [FOREIGN, FOREIGN, null])])).toBe("stop");
  // A registration that is the web monitor's own is not asked to go, so
  // the browser did not say that it went.
  const own = `${ADDRESS}/notify/worker.js`;
  expect(
    await said([registration(`${ADDRESS}/notify/`, OWN())], tab().storage, { scriptURL: own }),
  ).toBe("stop");
  // One that does not list them did not say that any went.
  expect(
    await removed({
      address: ADDRESS,
      storage: tab().storage,
      workers: { controller: { scriptURL: FOREIGN }, getRegistrations: refuses },
      caches: undefined,
    }),
  ).toBe("stop");
});

test("a page that no worker controls starts and does not touch the tab's storage", async () => {
  expect(await said([foreign()], none, null)).toBe("start");
  // Nor does it ask for the storage.
  let touched = 0;
  const counted = () => {
    touched += 1;
    return tab().storage();
  };
  expect(await said([foreign()], counted, null)).toBe("start");
  expect(touched).toBe(0);
  // A browser with no workers has none that controls the page.
  expect(
    await removed({ address: ADDRESS, storage: none, workers: undefined, caches: undefined }),
  ).toBe("start");
});

test("the tab keeps a marker across the one reload, and the next page deletes it", async () => {
  const { held, storage } = tab();
  expect(await said([foreign()], storage)).toBe("reload");
  expect([...held]).toEqual([["released", ""]]);

  // The next page is under a worker still: it stops, and the marker is gone.
  expect(await said([foreign()], storage)).toBe("stop");
  expect([...held]).toEqual([]);
  // A reload by the user is a first try again.
  expect(await said([foreign()], storage)).toBe("reload");

  // The next page is under no worker: it starts, and forgets the marker
  // and nothing else.
  held.set("other", "kept");
  forget(storage);
  expect([...held]).toEqual([["other", "kept"]]);

  // A page that stops for another reason reads the marker away too, and
  // leaves none.
  held.set("released", "");
  expect(await said([foreign(async () => false)], storage)).toBe("stop");
  expect([...held]).toEqual([["other", "kept"]]);
  expect(await said([foreign(async () => false)], storage)).toBe("stop");
  expect([...held]).toEqual([["other", "kept"]]);
});

test("a tab that allows no session storage stops under a worker, and starts under none", async () => {
  const refused = () => {
    throw new Error("no storage");
  };
  expect(await said([foreign()], refused)).toBe("stop");
  // It can read but not write: the next page could not tell.
  const reads = () => ({
    getItem: () => null,
    removeItem: () => {},
    setItem: refused,
  });
  expect(await said([foreign()], reads)).toBe("stop");
  // It can write but not read: the page cannot tell whether it reloaded.
  const { held, storage } = tab();
  const writes = () => ({ ...storage(), getItem: refused });
  expect(await said([foreign()], writes)).toBe("stop");
  expect([...held]).toEqual([]);
  // Forgetting where there is no storage does nothing.
  forget(refused);
});

test("what became of each foreign registration is what the browser said, and no for a refusal", async () => {
  const refuses = () => Promise.reject(new Error("refused"));
  const asked = await unregistered(ADDRESS, {
    controller: null,
    getRegistrations: async () => [
      foreign(),
      foreign(async () => false),
      foreign(refuses),
      registration(`${ADDRESS}/notify/`, OWN()),
      registration(`${ADDRESS}/waits/`, [FOREIGN, FOREIGN, null]),
    ],
  });
  expect(asked).toStrictEqual([
    { script: FOREIGN, gone: true },
    { script: FOREIGN, gone: false },
    { script: FOREIGN, gone: false },
    { script: undefined, gone: true },
  ]);
});
