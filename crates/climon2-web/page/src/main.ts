// The page's one script. So far it draws an empty terminal that fills the
// page: xterm.js with its fit addon, in the shipped font. Signing in,
// sessions and everything else a web view does arrive with later tickets of
// spec #1300.
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";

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

const host = document.getElementById("terminal");
if (host) {
  open(host);
}
