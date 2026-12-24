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
import { forget, removed } from "./foreign";
import { Once, scanned } from "./link";
import { Outage } from "./loss";
import { suggested } from "./name";
import { Pairing } from "./pairing";
import { pairingPage } from "./pairing-page";
import { Schedule } from "./schedule";
import { secured, styled } from "./secure";
import { type Page, enter, start } from "./signin";
import { keep, kept } from "./store";
import { Versions } from "./versions";
import { Violations } from "./violations";
import { type WebView, webView } from "./web-view";

/** What the browser refused the page under its policy, from the script's first line on. */
const violations = new Violations();
document.addEventListener("securitypolicyviolation", (event) => violations.seen(event));

const element = (id: string) => document.getElementById(id) as HTMLElement;

const outage = new Outage();
const bar = new Bar({
  bar: element("lost"),
  says: element("lost-says"),
  at: element("lost-at"),
  trying: element("lost-trying"),
  retry: element("lost-retry"),
  more: element("lost-more"),
  view: element("view"),
});
/** The web view, once the page has signed in and until the browser is signed out. */
let shown: WebView | undefined;

/** Discards the web view, with everything it holds, and the bar. */
function discard(): void {
  shown?.close();
  shown = undefined;
  outage.over();
  bar.clear();
  element("view").hidden = true;
}

/**
 * Shows in the web view what the web monitor tells on `wire`, on which the
 * page has just answered its challenge. Where a web view is there already,
 * it goes on with this connection in place of the one before (web-view.ts).
 */
export function signedIn(wire: Wire): Live {
  element("pairing").hidden = true;
  shown ??= webView({ bar, outage, violations });
  return shown.begins(wire);
}

/** The page's attempts to be connected, which hear of the browser what may bring another. */
function attempts(): Attempts {
  const visible = () => document.visibilityState === "visible";
  const now = () => Date.now();
  const made = new Attempts(
    {
      shows: (trying) => bar.tries(trying),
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
  window.addEventListener("online", () => made.up());
  window.addEventListener("offline", () => made.down());
  element("lost-retry").addEventListener("click", () => made.retries());
  return made;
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
  const build = document.documentElement.dataset.build;
  const section = element("pairing");
  const reload = () => location.reload();
  element("reload").addEventListener("click", reload);
  element("lost-reload").addEventListener("click", reload);
  const connecting = attempts();
  const versions = new Versions({ storage: () => sessionStorage, reload, stop });
  let pairing: Pairing;
  const show = pairingPage(section, (code) => pairing.enter(code));
  const own: Page = {
    kept: async () => {
      const pair = await kept(indexedDB);
      return pair && credential(pair);
    },
    connect: () => new WebSocket(`${location.origin.replace(/^http/, "ws")}/socket?build=${build}`),
    address: location.origin,
    pair(refused) {
      // Nothing of a session stays on a page that is not signed in.
      discard();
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
        name: suggested(navigator.userAgent),
        show,
        paired: (credential) => enter(own, credential),
      });
      section.hidden = false;
      show({ at: "entering", said: refused ? "revoked" : null });
      const code = linked.take();
      if (code !== null) {
        void pairing.enter(code);
      }
    },
    view: signedIn,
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
