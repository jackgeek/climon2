// Puts the terminal on the page, and keeps the page told of the size at
// which a session fits there. The terminal never takes that size by itself:
// it is as large as the web monitor's last `show` says.
import { FitAddon } from "@xterm/addon-fit";
import { type Emulator, FONT } from "./emulator";
import { heard } from "./input";

/** What the fit addon measured: nothing where the terminal is not to be seen. */
export type Fitted = { cols: number; rows: number } | undefined;

/** The terminal on the page. */
export type Opened = {
  /** The cells may have another size, so that others fit: `fits` is given them. */
  measures(): void;
  /** Discards the terminal, with everything it holds. */
  close(): void;
};

/**
 * Opens the terminal of `emulator` in `host` once the page has its font, by
 * which cells are measured, and gives `fits` what fits there, then and
 * whenever `host` changes its size. `ready` is told when the terminal is
 * there. One that cannot be opened is an error of the page's (failing.ts).
 */
export function opened(
  host: HTMLElement,
  emulator: Emulator,
  fits: (fitted: Fitted) => void,
  ready: () => void,
): Opened {
  const { terminal } = emulator;
  const fit = new FitAddon();
  terminal.loadAddon(fit);
  let measures = () => {};
  const sized = new ResizeObserver(() => measures());
  let discarded = false;
  let deaf = () => {};
  const fonts = [400, 700].map((weight) =>
    document.fonts.load(`${weight} ${terminal.options.fontSize}px ${FONT}`),
  );
  const opens = () => {
    if (!discarded) {
      terminal.open(host);
      deaf = heard(host, emulator);
      ready();
      measures = () => fits(fit.proposeDimensions());
      // It says the size at once, and then each new one.
      sized.observe(host);
    }
  };
  void Promise.allSettled(fonts).then(opens).catch(reportError);
  return {
    measures: () => measures(),
    close() {
      discarded = true;
      sized.disconnect();
      deaf();
      terminal.dispose();
    },
  };
}
