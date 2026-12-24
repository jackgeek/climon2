// A drag with Shift selects text while a program has the mouse. xterm.js does
// so by itself, but on a Mac, where it goes by the Option key and a setting.
// There this gives it a press with Shift as one with Option, and leaves every
// other press, with Option too, to the program.
import type { Terminal } from "@xterm/xterm";

/** What is read and set of the terminal. */
export type Pointed = {
  readonly modes: Pick<Terminal["modes"], "mouseTrackingMode">;
  readonly options: Pick<Terminal["options"], "macOptionClickForcesSelection">;
};

/** The names a browser gives a Mac, as xterm.js knows them. */
const MAC = /^Mac/;

/** Has `terminal`, on the platform that the browser names `platform`, take `press` so. */
export function presses(press: MouseEvent, { modes, options }: Pointed, platform: string): void {
  const selects = MAC.test(platform) && press.shiftKey && modes.mouseTrackingMode !== "none";
  options.macOptionClickForcesSelection = selects;
  if (selects) {
    Object.defineProperty(press, "altKey", { value: true });
  }
}
