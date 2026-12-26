// Draws what the tabs of Settings say of this browser and of what its web
// monitor offers. How the panel opens, closes and changes its tab is
// sheet.ts's. A setting comes with the ticket that gives it something to do,
// and takes the place of the line that says it is not there yet. The
// notification switches are notifications-panel.ts's.
import type { Setup } from "./messages";
import { plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** Says what `setup` told of this browser, or nothing of it once the web view is closed. */
export function settings(setup: Setup | undefined): void {
  plain(element("browser-id"), "settings", setup?.browser);
  plain(element("browser-address"), "settings", setup?.address);
}
