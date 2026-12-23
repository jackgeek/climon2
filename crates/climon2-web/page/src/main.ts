// The page's one script. A browser that is not paired is shown the pairing
// page. A paired one signs in and is shown the web view: so far the list of
// the user's sessions above an empty terminal that fills the page, xterm.js
// with its fit addon in the shipped font. Everything else a web view does
// arrives with later tickets of spec #1300.
//
// This file joins the page's parts to the browser: its document, its
// storage, its requests and its sockets. What the page decides is in the
// parts.
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { type Wire, begin } from "./connection";
import { credential, made } from "./credential";
import { draw } from "./list";
import { hello } from "./messages";
import { suggested } from "./name";
import { Pairing } from "./pairing";
import { pairingPage } from "./pairing-page";
import { Rows } from "./rows";
import { type Page, enter, start } from "./signin";
import { keep, kept } from "./store";

const FONT = '"JetBrains Mono", monospace';

/** Opens a terminal in `host`, sized to it, and keeps it sized to it. */
export function open(host: HTMLElement): Terminal {
  const terminal = new Terminal({ fontFamily: FONT, theme: { background: "#14161b" } });
  const fit = new FitAddon();
  terminal.loadAddon(fit);
  terminal.open(host);
  fit.fit();
  new ResizeObserver(() => fit.fit()).observe(host);
  return terminal;
}

const element = (id: string) => document.getElementById(id) as HTMLElement;
let terminal: Terminal | undefined;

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
  terminal ??= open(host);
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

/** The page as the browser has it. */
function page(): Page {
  const build = document.documentElement.dataset.build;
  const section = element("pairing");
  let pairing: Pairing;
  const show = pairingPage(section, (code) => pairing.enter(code));
  const opened: Page = {
    kept: async () => {
      const pair = await kept(indexedDB);
      return pair && credential(pair);
    },
    connect: () => new WebSocket(`${location.origin.replace(/^http/, "ws")}/socket?build=${build}`),
    address: location.origin,
    pair() {
      // Nothing of a session stays on a page that is not signed in.
      const list = element("sessions");
      list.hidden = true;
      list.replaceChildren();
      element("terminal").hidden = true;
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
          return answer.status === 200 ? answer.json() : {};
        },
        name: suggested(navigator.userAgent),
        show,
        paired: (credential) => enter(opened, credential),
      });
      section.hidden = false;
      show({ at: "entering", said: null });
    },
    view: (wire) => signedIn(wire, () => {}),
  };
  return opened;
}

if (document.getElementById("pairing")) {
  const opened = page();
  // The script has started, so the document's text that it did not goes.
  element("not-started").remove();
  void start(opened);
}
