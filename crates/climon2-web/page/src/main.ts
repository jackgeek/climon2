// The page's one script. It draws an empty terminal that fills the page,
// xterm.js with its fit addon in the shipped font, and lists the sessions
// above it once the page has signed in. Signing in arrives with #1336, which
// calls `signedIn`; everything else a web view does arrives with later
// tickets of spec #1300.
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { begin } from "./connection";
import { draw } from "./list";
import { hello } from "./messages";
import { Rows } from "./rows";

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

/**
 * Lists the sessions that the web monitor tells of on `socket`, on which the
 * page has just answered its challenge. `lost` is called once, when the
 * connection is over; the rows stay as they were.
 */
export function signedIn(socket: WebSocket, lost: () => void): void {
  const list = document.getElementById("sessions") as HTMLElement;
  const rows = new Rows();
  begin(socket, hello(document.visibilityState === "visible", document.hasFocus()), {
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

const host = document.getElementById("terminal");
if (host) {
  open(host);
}
