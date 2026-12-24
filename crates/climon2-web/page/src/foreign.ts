// What another program left in the browser at the web monitor's address
// (resolution #1014, item 29; threat model, THR-19). A program that answered
// here while the web monitor was stopped may have registered a worker and
// filled the page cache, and a browser keeps both. On every start, before
// it signs in, the page unregisters every worker but the web monitor's own
// and deletes every cache: the page keeps none. It starts only under no
// worker.
//
// The web monitor's own worker is the notification worker, at one fixed
// scope that holds no page and with one fixed script. A registration is its
// own only when both are exactly those.
//
// A worker that is unregistered goes on controlling the pages it controls
// until they are loaded again. So a page that finds itself controlled
// removes as above and then does one of two things, and nothing else on
// that load: no sign-in, no pairing page, no request.
//
// - It reloads, when the browser lists no foreign registration after the
//   page asked it to remove them. The next load is then under no worker.
// - It stops, when one is still listed, when the browser does not list
//   them, or when the page is here by such a reload already. The document
//   goes on saying that climon2 could not start and what to do. So there
//   is no loop of reloads, and the user is not kept out: a reload tries
//   again, and clearing the site's data ends it.
//
// What decides is what is left, not what the browser answered to each
// request: a browser may remove a registration by itself just before the
// page asks, and then lists none, or answers that there was none to remove.
// Whoever removed it, the next load is free. The reload is safe either way,
// because nothing rests on it: only a page that no worker controls starts,
// and a page that is under a worker after the reload stops.
//
// Across that one reload the tab keeps a marker in its session storage, as
// versions.ts does across its own. The next page deletes it. A tab that
// allows no session storage cannot tell that it reloaded, so its page
// stops.
//
// Any worker that controls the page is foreign: the web monitor's own has
// a scope that holds no page. The rule makes no exception for it, and
// needs none while that stays so: a page that it controlled would reload
// once and then stop.
//
// What the browser refuses to list or to remove does not keep the rest: the
// rest is removed. The limit of all this is in the threat model: a browser
// that opened this address while another program answered should be paired
// again.

/** The scope of the web monitor's own worker, below the page's address. */
const OWN_SCOPE = "/notify/";

/** The script of the web monitor's own worker, below the page's address. */
const OWN_SCRIPT = "/notify/worker.js";

/** The marker's name. It holds nothing but that the page reloaded itself. */
const MARKER = "released";

/** The tab's session storage. It throws where the browser allows none. */
type Kept = () => Pick<Storage, "getItem" | "setItem" | "removeItem">;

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
type Workers = {
  /** The worker that controls the page, where one does. */
  controller: object | null;
  getRegistrations(): Promise<readonly Registration[]>;
};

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
  /** The tab's session storage. */
  storage: Kept;
};

/**
 * What the page does once the removal is over: it starts, or reloads and
 * does nothing else, or stops and does nothing else.
 */
export type Next = "start" | "reload" | "stop";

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

/**
 * Reads the marker and deletes it: whether the page before this one left
 * it. A page that cannot tell takes it that it did.
 */
function unmarked(storage: Kept): boolean {
  try {
    const kept = storage();
    const found = kept.getItem(MARKER) !== null;
    kept.removeItem(MARKER);
    return found;
  } catch {
    return true;
  }
}

/**
 * Leaves the marker for the next page, and says what the page does: it
 * reloads. A page that could not leave it could reload without end, so it
 * stops.
 */
function marked(storage: Kept): Next {
  try {
    storage().setItem(MARKER, "");
    return "reload";
  } catch {
    return "stop";
  }
}

/**
 * Deletes the marker that a page may have left before it reloaded. A page
 * that starts does this, once it is under no worker.
 */
export function forget(storage: Kept): void {
  try {
    storage().removeItem(MARKER);
  } catch {
    // A tab with no session storage holds no marker.
  }
}

/**
 * The registrations of `workers` that are not the web monitor's own at
 * `address`. It fails where the browser does not list them.
 */
async function foreign(address: string, workers: Workers): Promise<Registration[]> {
  const registrations = await workers.getRegistrations();
  return registrations.filter((registration) => !own(registration, address));
}

/**
 * Asks the browser to unregister every worker of `workers` but the web
 * monitor's own at `address`. It is over when the browser has answered for
 * each, and what it answered decides nothing.
 */
async function unregistered(address: string, workers: Workers): Promise<void> {
  const found = await foreign(address, workers).catch(() => []);
  await Promise.allSettled(found.map((registration) => registration.unregister()));
}

/**
 * Asks the browser to unregister the web monitor's own worker at `address`,
 * the notification worker, as "Forget this browser" does (resolution #1014,
 * item 24). It is over when the browser has answered for each registration
 * of it. A browser with no workers, or one that does not list them, has
 * none to unregister.
 */
export async function withdrawn(address: string, workers: Workers | undefined): Promise<void> {
  if (!workers) {
    return;
  }
  const ours = await workers.getRegistrations().then(
    (found) => found.filter((registration) => own(registration, address)),
    () => [],
  );
  await Promise.allSettled(ours.map((registration) => registration.unregister()));
}

/**
 * Whether a foreign registration of `workers` is left. A page that the
 * browser does not tell takes it that one is.
 */
function stays(address: string, workers: Workers): Promise<boolean> {
  return foreign(address, workers).then(
    (left) => left.length > 0,
    () => true,
  );
}

/** Deletes every cache of `caches`. */
async function emptied(caches: Caches): Promise<void> {
  const names = await caches.keys().catch(() => []);
  await Promise.allSettled(names.map((name) => caches.delete(name)));
}

/**
 * Unregisters every worker of `workers` but the web monitor's own at
 * `address`, and says what the page does next. A page that no worker
 * controls starts. A controlled one then looks at what is left: it reloads
 * when no foreign registration is, and it has not reloaded for this yet,
 * and stops otherwise. Only a controlled page reads the tab's storage, and
 * only one that reloads writes to it.
 */
async function freed(address: string, workers: Workers, storage: Kept): Promise<Next> {
  await unregistered(address, workers);
  if (workers.controller === null) {
    return "start";
  }
  const again = unmarked(storage);
  const left = await stays(address, workers);
  return left || again ? "stop" : marked(storage);
}

/**
 * Removes from the browser every worker but the web monitor's own, and
 * every cache. It is over when the browser has done all of it, or refused,
 * and says what the page does next. A browser with no workers has none
 * that controls the page.
 */
export async function removed({ address, workers, caches, storage }: Browser): Promise<Next> {
  const none: Next = "start";
  const [step] = await Promise.all([
    workers ? freed(address, workers, storage) : none,
    caches ? emptied(caches) : undefined,
  ]);
  return step;
}
