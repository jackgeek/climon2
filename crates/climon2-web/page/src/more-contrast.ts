// Draws the text of a session with the contrast that its user asked for by
// the preference `minimum_contrast`. xterm.js sees to every text but a dim
// one, whose colour is set here (lifting.ts) each time that xterm.js has drawn
// it and before the browser shows that.
import type { Terminal } from "@xterm/xterm";
import { LEAST, lifted } from "./lifting";

/** What xterm.js calls a cell whose text is dim, but for one that a block cursor is on, which has the cursor's colours. */
const DIM = ".xterm-dim:not(.xterm-cursor-block)";

export class MoreContrast {
  private readonly drawn = new MutationObserver((changes) => {
    const added = changes.flatMap(({ addedNodes }) => [...addedNodes]);
    // What was drawn anew since is on the page no more, and has no colour.
    const dim = added.filter((one): one is HTMLElement => one instanceof HTMLElement && one.isConnected && one.matches(DIM));
    // All are read before any is changed, so that the browser works the styles out once.
    const lifts = dim.map((one) => {
      const { color, backgroundColor } = getComputedStyle(one);
      return lifted(color, backgroundColor);
    });
    dim.forEach((one, at) => {
      // What needs none keeps the colour that xterm.js gave it.
      one.style.color = lifts[at] || one.style.color;
    });
  });

  /** `host` is where `terminal` is, or will be, open. */
  constructor(
    private readonly terminal: Terminal,
    private readonly host: HTMLElement,
  ) {}

  /** Has the text drawn with more contrast from now on, or as its program has it. */
  turns(on: boolean): void {
    const { options } = this.terminal;
    if (on === (options.minimumContrastRatio === LEAST)) {
      return;
    }
    this.host.classList.toggle("contrast", on);
    if (on) {
      this.drawn.observe(this.host, { childList: true, subtree: true });
    } else {
      this.drawn.disconnect();
    }
    // The terminal draws all of its text anew.
    options.minimumContrastRatio = on ? LEAST : 1;
  }
}
