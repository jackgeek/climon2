import { expect, test } from "bun:test";
import { type Registration, own, removed } from "../src/foreign";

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
    workers: {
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
      workers: {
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
  await removed({ address: ADDRESS, workers: undefined, caches: caches(["left"], did) });
  expect(did).toEqual(["delete left"]);
  did.length = 0;
  await removed({
    address: ADDRESS,
    workers: {
      getRegistrations: async () => [registration(`${ADDRESS}/`, [null, null, null], did)],
    },
    caches: undefined,
  });
  expect(did).toEqual([`unregister ${ADDRESS}/`]);
  await removed({ address: ADDRESS, workers: undefined, caches: undefined });
});

test("what the browser refuses to remove does not keep the rest, and the page goes on", async () => {
  const refuses = () => Promise.reject(new Error("refused"));
  const did: Did = [];
  // The browser lists neither: there is nothing to remove.
  await removed({
    address: ADDRESS,
    workers: { getRegistrations: refuses },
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
    workers: { getRegistrations: refuses },
    caches: caches(["left"], did),
  });
  expect(did).toEqual(["delete left"]);
  did.length = 0;
  await removed({
    address: ADDRESS,
    workers: {
      getRegistrations: async () => [registration(`${ADDRESS}/`, [null, null, null], did)],
    },
    caches: { keys: refuses, delete: refuses },
  });
  expect(did).toEqual([`unregister ${ADDRESS}/`]);
  // One that cannot be removed does not keep the next.
  did.length = 0;
  await removed({
    address: ADDRESS,
    workers: {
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
