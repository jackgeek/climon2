// Puts the terminal on the page, and keeps the page told of the size at
// which a session fits there. The terminal never takes that size by itself:
// it is as large as the web monitor's last `show` says.
import { FitAddon } from "@xterm/addon-fit";
import { type Emulator, FONT, FONT_SIZE } from "./emulator";

/** What the fit addon measured: nothing where the terminal is not to be seen. */
type Fitted = { cols: number; rows: number } | undefined;

/**
 * Opens the terminal of `emulator` in `host` once the page has its font, by
 * which cells are measured, and gives `fits` what fits there, then and
 * whenever `host` changes its size. Returns what discards the terminal, with
 * everything it holds.
 */
export function opened(
  host: HTMLElement,
  { terminal }: Emulator,
  fits: (fitted: Fitted) => void,
): () => void {
  const fit = new FitAddon();
  terminal.loadAddon(fit);
  const sized = new ResizeObserver(() => fits(fit.proposeDimensions()));
  // A paste is a message of its own, which the page does not send yet.
  const paste = (event: Event) => {
    event.preventDefault();
    event.stopPropagation();
  };
  host.addEventListener("paste", paste, true);
  let discarded = false;
  const fonts = [400, 700].map((weight) =>
    document.fonts.load(`${weight} ${FONT_SIZE}px ${FONT}`),
  );
  void Promise.allSettled(fonts).then(() => {
    if (!discarded) {
      terminal.open(host);
      // It says the size at once, and then each new one.
      sized.observe(host);
    }
  });
  return () => {
    discarded = true;
    sized.disconnect();
    host.removeEventListener("paste", paste, true);
    terminal.dispose();
  };
}
