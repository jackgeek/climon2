// The page's one script. Where the browser gives it no secure context it
// says so and does nothing else (secure.ts). Anywhere else it first removes
// what another program left in the browser at this address, and where a
// worker of such a program controls the page it reloads, or stops, and
// does nothing else (foreign.ts). A browser that is not paired is then
// shown the pairing page. A paired one signs in and is shown the web view:
// so far the list of the user's sessions above an empty terminal that fills
// the page, xterm.js with its fit addon in the shipped font. Everything else
// a web view does arrives with later tickets of spec #1300.
//
// This file joins the page's parts to the browser: its document, its
// storage, its requests and its sockets. What the page decides is in the
// parts.
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { type Wire, begin } from "./connection";
import { credential, made } from "./credential";
import { forget, removed } from "./foreign";
import { Once, scanned } from "./link";
import { draw } from "./list";
import { hello } from "./messages";
import { suggested } from "./name";
import { Pairing } from "./pairing";
import { pairingPage } from "./pairing-page";
import { Rows } from "./rows";
import { secured } from "./secure";
import { type Page, enter, start } from "./signin";
import { keep, kept } from "./store";
import { Versions } from "./versions";

const FONT = '"JetBrains Mono", monospace';

/**
 * Opens a terminal in `host`, sized to it, and keeps it sized to it. Returns
 * what discards it, with everything it holds.
 */
export function open(host: HTMLElement): () => void {
  const terminal = new Terminal({ fontFamily: FONT, theme: { background: "#14161b" } });
  const fit = new FitAddon();
  terminal.loadAddon(fit);
  terminal.open(host);
  fit.fit();
  const sized = new ResizeObserver(() => fit.fit());
  sized.observe(host);
  return () => {
    sized.disconnect();
    terminal.dispose();
  };
}

const element = (id: string) => document.getElementById(id) as HTMLElement;
/** Discards the terminal that is open, if one is. */
let discard: (() => void) | undefined;

/**
 * Shows the web view, and lists in it the sessions that the web monitor
 * tells of on `wire`, on which the page has just answered its challenge.
 * `lost` is called once, when the connection is over; the rows stay as they
 * were.
 */
export function signedIn(wire: Wire, lost: () => void): void {
  const list = element("sessions");
  const host = element("terminal");
  element("pairing").hidden = true;
  host.hidden = false;
  discard ??= open(host);
  const rows = new Rows();
  begin(wire, hello(document.visibilityState === "visible", document.hasFocus()), {
    told(message) {
      if (message.type === "sessions") {
        rows.take(message);
        draw(list, rows.listed());
        list.hidden = false;
      }
    },
    lost,
  });
}

/**
 * Discards everything of the user's sessions that the page holds: the list
 * and the terminal, with what it showed and its history.
 */
function clear(): void {
  const list = element("sessions");
  list.hidden = true;
  list.replaceChildren();
  element("terminal").hidden = true;
  discard?.();
  discard = undefined;
}

/** Shows that the page is out of date, and a button that loads it again. */
function stop(): void {
  clear();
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
  const versions = new Versions({ storage: () => sessionStorage, reload, stop });
  let pairing: Pairing;
  const show = pairingPage(section, (code) => pairing.enter(code));
  const opened: Page = {
    kept: async () => {
      const pair = await kept(indexedDB);
      return pair && credential(pair);
    },
    connect: () => new WebSocket(`${location.origin.replace(/^http/, "ws")}/socket?build=${build}`),
    address: location.origin,
    pair(refused) {
      // Nothing of a session stays on a page that is not signed in.
      clear();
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
        paired: (credential) => enter(opened, credential),
      });
      section.hidden = false;
      show({ at: "entering", said: refused ? "revoked" : null });
      const code = linked.take();
      if (code !== null) {
        void pairing.enter(code);
      }
    },
    view: (wire) => signedIn(wire, () => {}),
    match: () => versions.match(),
    differ: () => versions.differ(),
  };
  return opened;
}

if (document.getElementById("pairing")) {
  // The script has started, so the document's text that it did not goes.
  element("not-started").remove();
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
          const opened = page();
          forget(() => sessionStorage);
          start(opened);
        } else if (next === "reload") {
          location.reload();
        }
      }),
    refuse() {
      element("not-secure").hidden = false;
    },
  });
}
