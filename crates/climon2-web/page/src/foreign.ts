// What another program left in the browser at the web monitor's address
// (resolution #1014, item 29; threat model, THR-19). A program that answered
// here while the web monitor was stopped may have registered a worker and
// filled the page cache, and a browser keeps both. On every start, before
// it signs in, the page unregisters every worker but the web monitor's own
// and deletes every cache: the page keeps none.
//
// The web monitor's own worker is the notification worker, at one fixed
// scope that holds no page and with one fixed script. A registration is its
// own only when both are exactly those.
//
// What the browser refuses to list or to remove stops nothing: the rest is
// removed, and the page goes on. The limit of all this is in the threat
// model: a browser that opened this address while another program answered
// should be paired again.

/** The scope of the web monitor's own worker, below the page's address. */
const OWN_SCOPE = "/notify/";

/** The script of the web monitor's own worker, below the page's address. */
const OWN_SCRIPT = "/notify/worker.js";

/** A worker, as the browser has it. */
type Worker = { scriptURL: string };

/** A worker's registration, as the browser has it. */
export type Registration = {
  scope: string;
  installing: Worker | null;
  waiting: Worker | null;
  active: Worker | null;
  unregister(): Promise<boolean>;
};

/** The browser's workers: `navigator.serviceWorker`. */
type Workers = { getRegistrations(): Promise<readonly Registration[]> };

/** The browser's page cache: `caches`. */
type Caches = { keys(): Promise<string[]>; delete(name: string): Promise<boolean> };

/** What of the browser the removal uses. */
export type Browser = {
  /** The address the page was loaded from, as the browser states it. */
  address: string;
  /** Its workers, where it has any. */
  workers: Workers | undefined;
  /** Its page cache, where it has one. */
  caches: Caches | undefined;
};

/**
 * Whether `registration` is the web monitor's own at `address`: it has the
 * own scope, and every worker of it runs the own script.
 */
export function own(registration: Registration, address: string): boolean {
  const { installing, waiting, active } = registration;
  const scripts = [installing, waiting, active].flatMap((worker) => worker?.scriptURL ?? []);
  return (
    registration.scope === `${address}${OWN_SCOPE}` &&
    scripts.every((script) => script === `${address}${OWN_SCRIPT}`)
  );
}

/** Unregisters every worker of `workers` but the web monitor's own at `address`. */
async function unregistered(address: string, workers: Workers): Promise<void> {
  const registrations = await workers.getRegistrations().catch(() => []);
  const foreign = registrations.filter((registration) => !own(registration, address));
  await Promise.allSettled(foreign.map((registration) => registration.unregister()));
}

/** Deletes every cache of `caches`. */
async function emptied(caches: Caches): Promise<void> {
  const names = await caches.keys().catch(() => []);
  await Promise.allSettled(names.map((name) => caches.delete(name)));
}

/**
 * Removes from the browser every worker but the web monitor's own, and
 * every cache. It is over when the browser has done all of it, or refused.
 */
export async function removed({ address, workers, caches }: Browser): Promise<void> {
  await Promise.all([
    workers ? unregistered(address, workers) : undefined,
    caches ? emptied(caches) : undefined,
  ]);
}
