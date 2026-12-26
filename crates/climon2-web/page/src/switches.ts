// Draws the switches of Settings that are preferences, which every paired
// browser shares, and hears them. A switch is in the document already. Those
// of this browser's notifications are notifications-panel.ts's.
import type { Choices } from "./choices";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The preference of each switch, by the ID of its button. */
const SWITCHES = {
  "screen-reader": "screen_reader_mode",
  "minimum-contrast": "minimum_contrast",
  "phone-zoom": "phone_zoom",
} as const;
type Switched = (typeof SWITCHES)[keyof typeof SWITCHES];
const EACH = Object.entries(SWITCHES);

/** Has `turns` told of each switch that the user turns on or off, until `signal`. */
export function hearsSwitches(turns: (name: Switched, on: boolean) => void, signal: AbortSignal): void {
  for (const [id, name] of EACH) {
    const part = element(id);
    part.addEventListener("click", () => turns(name, part.getAttribute("aria-checked") !== "true"), { signal });
  }
}

/** Draws each as the preferences hold `now`. */
export function drawSwitches(now: Choices["now"]): void {
  for (const [id, name] of EACH) {
    element(id).setAttribute("aria-checked", String(now[name]));
  }
}
