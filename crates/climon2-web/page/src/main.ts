// The page's one script. Where the browser gives it no secure context it
// says so and does nothing else (secure.ts). Anywhere else it first removes
// what another program left in the browser at this address, and where a
// worker of such a program controls the page it reloads, or stops, and
// does nothing else (foreign.ts). A browser that is not paired is then
// shown the pairing page. A paired one signs in and is shown the web view:
// so far the list of the user's sessions above the terminal that draws the
// one they choose and takes what they type. Everything else a web view does
// arrives with later tickets of spec #1300.
//
// This file joins the page's parts to the browser: its document, its
// storage, its requests and its sockets. What the page decides is in the
// parts.
import type { Bytes } from "./bytes";
import { type Wire, begin } from "./connection";
import { credential, made } from "./credential";
import { Emulator } from "./emulator";
import { forget, removed } from "./foreign";
import { Once, scanned } from "./link";
import { draw } from "./list";
import { type Size, hello } from "./messages";
import { suggested } from "./name";
import { Pairing } from "./pairing";
import { pairingPage } from "./pairing-page";
import { Reports, reported, room } from "./report";
import { Rows } from "./rows";
import { opened } from "./screen";
import { secured } from "./secure";
import { Showing } from "./showing";
import { type Page, enter, start } from "./signin";
import { keep, kept } from "./store";
import { Versions } from "./versions";

const element = (id: string) => document.getElementById(id) as HTMLElement;
/** Discards the terminal that is open, and what listens for it, if one is. */
let discard = () => {};

/**
 * Shows the web view, and in it what the web monitor tells of on `wire`, on
 * which the page has just answered its challenge: the list of the user's
 * sessions, and the one the user chooses. `lost` is called once, when the
 * connection is over; what the page shows stays as it was.
 */
export function signedIn(wire: Wire, lost: () => void): void {
  discard();
  const list = element("sessions");
  const host = element("terminal");
  element("pairing").hidden = true;
  host.hidden = false;

  const send = (message: string | Bytes) => wire.send(message);
  let size: Size | null = null;
  let scrolled = false;
  const report = () =>
    reported({
      visible: document.visibilityState === "visible",
      focused: document.hasFocus(),
      size,
      scrolled,
    });
  const first = report();
  const reports = new Reports(first, send);
  const says = () => reports.now(report());

  const emulator = new Emulator({
    typed: (kind, input) => showing.typed(kind, input),
    pasted: (text) => showing.pasted(text),
    scrolled(back) {
      scrolled = back;
      says();
    },
  });
  const showing = new Showing(send, emulator);
  const rows = new Rows();
  let selected: string | null = null;
  const listed = () =>
    draw(list, rows.listed(), {
      selected,
      choose(session) {
        showing.select(session);
        emulator.terminal.focus();
      },
    });

  begin(wire, hello(first), {
    told(message) {
      switch (message.type) {
        case "sessions":
          rows.take(message);
          listed();
          list.hidden = false;
          break;
        case "selection":
          selected = message.session;
          listed();
          showing.told(message);
          break;
        case "show":
        case "result":
          showing.told(message);
      }
    },
    bytes: (data) => showing.bytes(data),
    lost,
  });

  const close = opened(host, emulator, (fitted) => {
    size = room(fitted);
    says();
  });
  document.addEventListener("visibilitychange", says);
  window.addEventListener("focus", says);
  window.addEventListener("blur", says);
  discard = () => {
    document.removeEventListener("visibilitychange", says);
    window.removeEventListener("focus", says);
    window.removeEventListener("blur", says);
    close();
    discard = () => {};
  };
}

/**
 * Discards everything of the user's sessions that the page holds: the list
 * and the terminal, with what it showed and its history.
 */
function clear(): void {
  const list = element("sessions");
  list.hidden = true;
  draw(list, [], { selected: null, choose() {} });
  element("terminal").hidden = true;
  discard();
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
  const own: Page = {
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
        paired: (credential) => enter(own, credential),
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
  return own;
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
          const own = page();
          forget(() => sessionStorage);
          start(own);
        } else if (next === "reload") {
          location.reload();
        }
      }),
    refuse() {
      element("not-secure").hidden = false;
    },
  });
}
