// The page's one script. Where the browser gives it no secure context it
// says so and does nothing else (secure.ts). Anywhere else it first removes
// what another program left in the browser at this address, and where a
// worker of such a program controls the page it reloads, or stops, and
// does nothing else (foreign.ts). A browser that is not paired is then
// shown the pairing page. A paired one signs in and is shown the web view:
// the terminal that draws the session they choose and takes what they type, or
// the take control screen of a session that is shown elsewhere, with the
// user's sessions beside it in the wide layout and in a sheet on a phone. Everything else a
// web view does arrives with later tickets of spec #1300.
//
// What the page shows of its user's sessions is theirs to see for as long
// as it is connected, and for ten minutes after it was last told something
// (resolution #1015, items 6, 19 and 23). Then the web view is emptied, and
// the page goes on trying to connect under its bar. A page that its user
// leaves closes its socket and keeps nothing at all, and a copy of it that
// the browser brings back loads itself anew.
//
// From its first line the script keeps what the browser refuses it under the
// content security policy, and reports it on a connection it has signed in
// on, and nowhere else (violations.ts). A page whose stylesheet the browser
// refused does not start: the document goes on saying so.
//
// This file joins the page's parts to the browser: its document, its
// storage, its requests and its sockets. What the page decides is in the
// parts.
import { Attempts } from "./attempts";
import { Bar } from "./bar";
import type { Live, Wire } from "./connection";
import { credential, made } from "./credential";
import { Failing } from "./failing";
import { forget, removed } from "./foreign";
import { forgotten } from "./forgetting";
import { Once, scanned } from "./link";
import { Outage } from "./loss";
import { withdraw } from "./notifications-panel";
import { taken } from "./notified";
import { suggested } from "./name";
import { Pairing, type Said as Unpaired } from "./pairing";
import { able, request, used } from "./passkey";
import { pairingPage } from "./pairing-page";
import { Schedule } from "./schedule";
import { secured, styled } from "./secure";
import { type Page, enter, start } from "./signin";
import { drop, keep, kept } from "./store";
import { waits } from "./upgraded";
import { type Resumed, Versions } from "./versions";
import { Violations } from "./violations";
import { type WebView, webView } from "./web-view";

/** What the browser refused the page under its policy, from the script's first line on. */
const violations = new Violations();
document.addEventListener("securitypolicyviolation", (event) => violations.seen(event));

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the web view has of the document. It stays known once a page that cannot draw took it out. */
const view = element("view");
const bar = new Bar({
  bar: element("lost"),
  says: element("lost-says"),
  at: element("lost-at"),
  trying: element("lost-trying"),
  retry: element("lost-retry"),
  more: element("lost-more"),
  view,
});
/** What ends the page once it cannot draw. It is there before anything is drawn. */
let fails = () => {};
/** Whether the page can draw. */
const failing = new Failing(import.meta.url, () => fails());
window.addEventListener("error", (event) => failing.seen(event));
/** The web view, once the page has signed in and until the browser is signed out. */
let shown: WebView | undefined;
/**
 * The time without a connection. When the page was told nothing for ten
 * minutes, the web view is emptied and the bar alone is left, with the
 * keyboard on its button: what had it is gone.
 */
const outage = new Outage(
  () => Date.now(),
  (lost) => {
    shown?.empty();
    bar.show(lost);
    element("lost-retry").focus();
  },
);

/**
 * The number of the notification whose tap opened the page, until the page
 * has said it to the web monitor once. A page that is not signed in says
 * it to nobody.
 */
let tap = new Once<number>(null);

/**
 * What the page comes back to if it reloaded itself after an upgrade, until
 * it shows a web view. A page that is not signed in comes back to nothing.
 */
let resumed = new Once<Resumed>(null);

/** The page's address, for a notification's number to be taken out of. */
const address = () => ({
  hash: location.hash,
  path: location.pathname + location.search,
  replace: (path: string) => history.replaceState(history.state, "", path),
});

// A browser may put a notification's number in the address of a page that
// is open. A web view hands it to the web monitor (notifications-panel.ts).
// A page that shows none takes it out and says it to nobody.
window.addEventListener("hashchange", () => {
  if (!shown) {
    taken(address());
  }
});

/** Discards the web view, with everything it holds, and the bar. */
function discard(): void {
  failing.draws(false);
  shown?.close();
  shown = undefined;
  outage.over();
  bar.clear();
  view.hidden = true;
}

/**
 * Shows in the web view what the web monitor tells on `wire`, on which the
 * page has just answered its challenge. Where a web view is there already,
 * it goes on with this connection in place of the one before (web-view.ts).
 * `forgets` is called when the user has the browser forget its key there.
 * The user `asked` for the connection, or the page made it by itself.
 */
export function signedIn(
  wire: Wire,
  forgets: (revoke: () => void) => void = () => {},
  asked = false,
): Live {
  element("pairing").hidden = true;
  failing.draws(true);
  try {
    shown ??= webView({ bar, outage, violations, forgets, tapped: () => tap.take(), resumed: resumed.take() });
    return shown.begins(wire, asked);
  } catch (error) {
    // What signs the page in waits for it, and the browser would not tell of it.
    reportError(error);
    throw error;
  }
}

/**
 * The page cannot draw: it says so and offers Reload, takes no more input,
 * and leaves nothing of a session in the document. `stops` ends its
 * connection for good, so for the web monitor it is a page that was lost.
 * The page never loads itself again: what failed may fail each time.
 */
function broken(stops: () => void): void {
  element("pairing").hidden = true;
  element("cannot-draw").hidden = false;
  element("draw-again").focus();
  // The bar goes with the view: nothing is left to be emptied under it.
  outage.over();
  const closing = shown;
  shown = undefined;
  try {
    closing?.close();
  } finally {
    // What could not draw may not be able to clear itself either.
    view.remove();
    stops();
  }
}

/** The page's attempts to be connected, which hear of the browser what may bring another. */
function attempts(): Attempts {
  const visible = () => document.visibilityState === "visible";
  const now = () => Date.now();
  const made = new Attempts(
    {
      woke: () => outage.looks(),
      shows: (trying) => bar.tries(trying),
      reloads: () => location.reload(),
      ended: (code) => bar.show(outage.ends(code)),
      online: () => navigator.onLine,
      visible,
      now,
    },
    new Schedule(now, Math.random),
  );
  document.addEventListener("visibilitychange", () => {
    if (visible()) {
      made.wakes();
    }
  });
  // However the page comes back to its user, it looks first whether what
  // it shows is too old to be shown.
  window.addEventListener("pageshow", () => outage.looks());
  window.addEventListener("focus", () => outage.looks());
  window.addEventListener("online", () => made.up());
  window.addEventListener("offline", () => made.down());
  element("lost-retry").addEventListener("click", () => made.retries());
  return made;
}

/**
 * The user leaves the page, and `connecting` are its attempts: its socket
 * is closed, it connects no more, and nothing that it showed or held is
 * left, in the document or in the script, the user's drafts included. A
 * copy of this page that the browser kept and brings back, as its Back
 * button may, loads the page anew, as its user opening it does.
 */
function leaves(connecting: Attempts): void {
  window.addEventListener("pagehide", () => {
    connecting.stops();
    discard();
    document.body.replaceChildren();
  });
  window.addEventListener("pageshow", ({ persisted }) => {
    if (persisted) {
      location.reload();
    }
  });
}

/** Shows that the page is out of date, and a button that loads it again. */
function stop(): void {
  discard();
  element("pairing").hidden = true;
  element("out-of-date").hidden = false;
  element("reload").focus();
}

/** The page as the browser has it. */
function page(): Page {
  // Before anything else of a page that runs: the pairing code that a QR
  // code's link carries leaves the address, and the tab's history with it.
  // A page that refuses to run does not come here, and changes nothing.
  const linked = new Once(
    scanned({
      hash: location.hash,
      path: location.pathname + location.search,
      replace: (path) => history.replaceState(history.state, "", path),
    }),
  );
  // So does the number of a notification whose tap opened the page.
  tap = new Once(taken(address()));
  const build = document.documentElement.dataset.build;
  const section = element("pairing");
  const reload = () => location.reload();
  element("reload").addEventListener("click", reload);
  element("upgraded-reload").addEventListener("click", reload);
  element("lost-reload").addEventListener("click", reload);
  element("draw-again").addEventListener("click", reload);
  const connecting = attempts();
  fails = () => broken(() => connecting.stops());
  leaves(connecting);
  const versions = new Versions({
    storage: () => sessionStorage,
    reload,
    stop,
    session: () => shown?.session() ?? null,
    held: () => shown?.held() ?? [],
    waits(held) {
      discard();
      waits(held);
    },
  });
  resumed = new Once(versions.resumed);
  let pairing: Pairing;
  // Whether the browser keeps a key that the web monitor refused.
  let held = false;
  let forgetting = false;
  /**
   * "Forget this browser": deletes the browser's key, ends its subscription
   * to notifications and unregisters the notification worker, then has `revoke` ask the web monitor to revoke
   * this browser, where a web view asks, ends the page's connection for
   * good and shows the pairing page. It is the one place that deletes the
   * key.
   */
  const forgets = async (revoke: () => void = () => {}) => {
    if (forgetting) {
      return;
    }
    forgetting = true;
    const said = await forgotten({
      drop: () => drop(indexedDB),
      withdraw,
    });
    revoke();
    // What was sent is sent before the socket closes. The page connects no more.
    connecting.stops();
    pairs(said, said === "undeleted");
    forgetting = false;
  };
  // A browser without passkeys is offered none.
  const passkeys = able(globalThis);
  const show = pairingPage(
    section,
    (code) => pairing.enter(code),
    () => void forgets(),
    passkeys ? () => void pairing.passkey() : undefined,
  );
  /** Shows the pairing page and nothing else, which says `said`, in a browser that has `kept` a key or has none. */
  const pairs = (said: Unpaired | null, kept: boolean) => {
    // Nothing of a session stays on a page that is not signed in, and the
    // number of a notification is said by no page that had to pair first.
    // Nor does such a page come back to a session: its user had it pair.
    discard();
    tap.take();
    resumed.take();
    held = kept;
    pairing = new Pairing({
      make: made,
      keep: ({ pair }) => keep(indexedDB, pair),
      async post(path, body) {
        const answer = await fetch(`${path}?build=${build}`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
          cache: "no-store",
          credentials: "omit",
        });
        return versions.read(answer);
      },
      // The browser offers the passkeys that the user's devices hold for this
      // address's host name. What it returns goes on as it came.
      use: async (challenge) =>
        used(await navigator.credentials.get({ publicKey: request(challenge, location.hostname) })),
      name: suggested(navigator.userAgent),
      show: (state) => show(state, held),
      paired: (credential) => enter(own, credential),
    });
    section.hidden = false;
    show({ at: "entering", said }, held);
    const code = linked.take();
    if (code !== null) {
      void pairing.enter(code);
    }
  };
  const own: Page = {
    kept: async () => {
      const pair = await kept(indexedDB);
      return pair && credential(pair);
    },
    connect: () => new WebSocket(`${location.origin.replace(/^http/, "ws")}/socket?build=${build}`),
    address: location.origin,
    pair: (refused) => pairs(refused ? "revoked" : null, refused),
    view: (wire, asked) => signedIn(wire, (revoke) => void forgets(revoke), asked),
    connects: (attempt) => connecting.starts(attempt),
    match: () => versions.match(),
    differ: () => versions.differ(),
  };
  return own;
}

/** Starts the page, whose stylesheet the browser has taken. */
function open(): void {
  // The document's text for a page that did not start. It stays until the
  // page starts, or says something of its own in its place: a page that
  // stops says nothing but this.
  const text = element("not-started");
  // Nothing of the page is made before this: a page that refuses has read
  // and kept nothing. One that runs starts only when every worker but the
  // web monitor's own is gone, the page cache is empty and no worker
  // controls the page. Under a worker it reloads or stops, and the
  // document goes on saying that climon2 could not start.
  secured({
    secure: globalThis.isSecureContext,
    run: () =>
      void removed({
        address: location.origin,
        workers: navigator.serviceWorker,
        caches: globalThis.caches,
        storage: () => sessionStorage,
      }).then((next) => {
        if (next === "start") {
          const own = page();
          forget(() => sessionStorage);
          text.remove();
          start(own);
        } else if (next === "reload") {
          location.reload();
        }
      }),
    refuse() {
      text.remove();
      element("not-secure").hidden = false;
    },
  });
}

if (document.getElementById("pairing")) {
  styled(document.querySelector<HTMLLinkElement>('link[rel="stylesheet"]'), open);
}
