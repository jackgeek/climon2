import { expect, test } from "bun:test";
import { type Registration, forget, own, removed, withdrawn } from "../src/foreign";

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

/** The worker that controls a page under a foreign worker. */
const CONTROLLER = { scriptURL: FOREIGN };

/**
 * A browser's workers, with a foreign registration that the browser removes
 * when `removes` says so of what it was asked. It records in `did` what it
 * was asked.
 */
function browser(removes: (asked: Did) => boolean, did: Did = []) {
  const answers = async () => true;
  return {
    did,
    workers: {
      controller: CONTROLLER,
      async getRegistrations() {
        did.push("list");
        return removes(did) ? [] : [registration(`${ADDRESS}/`, [null, null, FOREIGN], did, answers)];
      },
    },
  };
}

/** A foreign registration whose active worker runs `FOREIGN`. */
const foreign = (unregister?: () => Promise<boolean>) =>
  registration(`${ADDRESS}/`, [null, null, FOREIGN], [], unregister);

/**
 * What the removal says of a browser that lists `first` when the page asks
 * what to remove and `then` when the page looks again, in a tab.
 */
const said = (
  first: Registration[],
  then: Registration[] = [],
  storage: Parameters<typeof removed>[0]["storage"] = tab().storage,
  controller: object | null = CONTROLLER,
) => {
  const lists = [first];
  return removed({
    address: ADDRESS,
    storage,
    workers: { controller, getRegistrations: async () => lists.pop() ?? then },
    caches: undefined,
  });
};

test("a controlled page reloads when no foreign registration is left after it asked, whoever removed it", async () => {
  const refuses = () => Promise.reject(new Error("refused"));
  // The browser removed it when it was asked to.
  expect(await said([foreign()])).toBe("reload");
  // The browser had removed it by itself: it lists none at all,
  expect(await said([])).toBe("reload");
  // or says that there was none to remove, or refuses.
  expect(await said([foreign(async () => false)])).toBe("reload");
  expect(await said([foreign(refuses)])).toBe("reload");
  // The web monitor's own registration is no foreign one, and may stay.
  const own = registration(`${ADDRESS}/notify/`, OWN());
  expect(await said([foreign(), own], [own])).toBe("reload");
  // The browser did not list them the first time, and lists none now.
  const { held, storage } = tab();
  let asked = 0;
  const workers = {
    controller: CONTROLLER,
    getRegistrations: async () => ((asked += 1) === 1 ? refuses() : []),
  };
  expect(await removed({ address: ADDRESS, storage, workers, caches: undefined })).toBe("reload");
  expect([...held]).toEqual([["released", ""]]);
});

test("a controlled page looks only after the browser has answered for every registration", async () => {
  // The browser removes the registration when it has been asked to, and
  // not before.
  const { did, workers } = browser((asked) => asked.includes(`unregister ${ADDRESS}/`));
  expect(await removed({ address: ADDRESS, storage: tab().storage, workers, caches: undefined })).toBe(
    "reload",
  );
  expect(did).toEqual(["list", `unregister ${ADDRESS}/`, "list"]);

  // It has not looked while one answer is still to come.
  let release = (_: boolean) => {};
  const waits = () => new Promise<boolean>((resolve) => (release = resolve));
  const lists: string[] = [];
  const removal = removed({
    address: ADDRESS,
    storage: tab().storage,
    workers: {
      controller: CONTROLLER,
      async getRegistrations() {
        lists.push("list");
        return lists.length === 1 ? [foreign(), foreign(waits)] : [];
      },
    },
    caches: undefined,
  });
  for (let turn = 0; turn < 20; turn += 1) {
    await Promise.resolve();
  }
  expect(lists).toEqual(["list"]);
  release(true);
  expect(await removal).toBe("reload");
  expect(lists).toEqual(["list", "list"]);
});

test("a controlled page stops when a foreign registration stays, or when it cannot tell", async () => {
  const refuses = () => Promise.reject(new Error("refused"));
  // It stays, whatever the browser said when it was asked to remove it.
  expect(await said([foreign()], [foreign()])).toBe("stop");
  expect(await said([foreign(async () => false)], [foreign(async () => false)])).toBe("stop");
  // One of two stays.
  expect(await said([foreign(), foreign()], [foreign()])).toBe("stop");
  // One is there that was not there before.
  expect(await said([], [foreign()])).toBe("stop");
  // Any that is not the web monitor's own counts: one with another script
  // than the controlling worker's, one with no active worker, one at another
  // scope, and one at the own scope with another script.
  for (const left of [
    registration(`${ADDRESS}/`, [null, null, `${ADDRESS}/other.js`]),
    registration(`${ADDRESS}/`, [FOREIGN, null, null]),
    registration(`${ADDRESS}/deep/`, [null, null, FOREIGN]),
    registration(`${ADDRESS}/notify/`, [null, null, `${ADDRESS}/notify/other.js`]),
  ]) {
    expect(await said([foreign()], [left])).toBe("stop");
  }
  // The browser does not list them when the page looks: it cannot tell.
  let asked = 0;
  const workers = {
    controller: CONTROLLER,
    getRegistrations: async () => ((asked += 1) === 1 ? [foreign()] : refuses()),
  };
  const { held, storage } = tab();
  expect(await removed({ address: ADDRESS, storage, workers, caches: undefined })).toBe("stop");
  expect([...held]).toEqual([]);
  // Nor either time.
  const never = { controller: CONTROLLER, getRegistrations: refuses };
  expect(await removed({ address: ADDRESS, storage, workers: never, caches: undefined })).toBe("stop");
});

test("the web monitor's own worker is no exception: a page it controls is freed like any other", async () => {
  // Its registration is not asked to go, and is no foreign one: with no
  // foreign registration left the page reloads once, and then stops.
  const own = () => registration(`${ADDRESS}/notify/`, OWN());
  const controller = { scriptURL: `${ADDRESS}/notify/worker.js` };
  const { storage } = tab();
  expect(await said([own()], [own()], storage, controller)).toBe("reload");
  expect(await said([own()], [own()], storage, controller)).toBe("stop");
});

test("a page that no worker controls starts, and touches neither the tab's storage nor the list again", async () => {
  expect(await said([foreign()], [foreign()], none, null)).toBe("start");
  expect(await said([], [], none, null)).toBe("start");
  // It asks for the list once, to remove what is there.
  let lists = 0;
  const workers = {
    controller: null,
    getRegistrations: async () => {
      lists += 1;
      return [foreign(async () => false)];
    },
  };
  expect(await removed({ address: ADDRESS, storage: none, workers, caches: undefined })).toBe("start");
  expect(lists).toBe(1);
  // Nor does it ask for the storage.
  let touched = 0;
  const counted = () => {
    touched += 1;
    return tab().storage();
  };
  expect(await said([foreign()], [], counted, null)).toBe("start");
  expect(touched).toBe(0);
  // A browser with no workers has none that controls the page.
  expect(
    await removed({ address: ADDRESS, storage: none, workers: undefined, caches: undefined }),
  ).toBe("start");
});

test("the tab keeps a marker across the one reload, and the next page deletes it", async () => {
  const { held, storage } = tab();
  expect(await said([foreign()], [], storage)).toBe("reload");
  expect([...held]).toEqual([["released", ""]]);

  // The next page is under a worker still, with no registration left: it
  // stops, and the marker is gone. There is no second reload.
  expect(await said([], [], storage)).toBe("stop");
  expect([...held]).toEqual([]);
  // A reload by the user is a first try again.
  expect(await said([foreign()], [], storage)).toBe("reload");

  // The next page is under no worker: it starts, and forgets the marker
  // and nothing else.
  held.set("other", "kept");
  forget(storage);
  expect([...held]).toEqual([["other", "kept"]]);

  // A page that stops because a registration stays reads the marker away
  // too, and leaves none.
  held.set("released", "");
  expect(await said([foreign()], [foreign()], storage)).toBe("stop");
  expect([...held]).toEqual([["other", "kept"]]);
  expect(await said([foreign()], [foreign()], storage)).toBe("stop");
  expect([...held]).toEqual([["other", "kept"]]);
});

test("a tab that allows no session storage stops under a worker, and starts under none", async () => {
  const refused = () => {
    throw new Error("no storage");
  };
  expect(await said([foreign()], [], refused)).toBe("stop");
  expect(await said([foreign()], [], refused, null)).toBe("start");
  // It can read but not write: the next page could not tell.
  const reads = () => ({
    getItem: () => null,
    removeItem: () => {},
    setItem: refused,
  });
  expect(await said([foreign()], [], reads)).toBe("stop");
  // It can write but not read: the page cannot tell whether it reloaded.
  const { held, storage } = tab();
  const writes = () => ({ ...storage(), getItem: refused });
  expect(await said([foreign()], [], writes)).toBe("stop");
  expect([...held]).toEqual([]);
  // Forgetting where there is no storage does nothing.
  forget(refused);
});

test("WSIGN-13: the notification worker is unregistered, and no other registration is touched", async () => {
  const did: Did = [];
  const registrations = [
    registration(`${ADDRESS}/`, [null, null, `${ADDRESS}/left.js`], did),
    registration(`${ADDRESS}/notify/`, OWN(), did),
    registration(`${ADDRESS}/notify/`, [null, null, `${ADDRESS}/notify/other.js`], did),
  ];
  await withdrawn(ADDRESS, { controller: null, getRegistrations: async () => registrations });
  expect(did).toEqual([`unregister ${ADDRESS}/notify/`]);
});

test("WSIGN-13: unregistering is over when the browser has answered, whatever it answered", async () => {
  // It says that it removed none, and it refuses.
  for (const answer of [async () => false, () => Promise.reject(new Error("refused"))]) {
    const did: Did = [];
    const one = registration(`${ADDRESS}/notify/`, OWN(), did, answer);
    const two = registration(`${ADDRESS}/notify/`, OWN(), did);
    await withdrawn(ADDRESS, { controller: null, getRegistrations: async () => [one, two] });
    expect(did).toEqual([`unregister ${ADDRESS}/notify/`, `unregister ${ADDRESS}/notify/`]);
  }
  // It waits for the browser's answer.
  let answered = () => {};
  const slow = registration(`${ADDRESS}/notify/`, OWN(), [], () => new Promise((resolve) => {
    answered = () => resolve(true);
  }));
  let done = false;
  const over = withdrawn(ADDRESS, { controller: null, getRegistrations: async () => [slow] }).then(() => {
    done = true;
  });
  await new Promise((resolve) => queueMicrotask(() => queueMicrotask(() => resolve(undefined))));
  expect(done).toBe(false);
  answered();
  await over;
  expect(done).toBe(true);
});

test("WSIGN-13: a browser with no workers, or one that does not list them, has none to unregister", async () => {
  await withdrawn(ADDRESS, undefined);
  await withdrawn(ADDRESS, {
    controller: null,
    getRegistrations: () => Promise.reject(new Error("not listed")),
  });
});
