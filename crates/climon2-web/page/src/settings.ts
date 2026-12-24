// Draws what the tabs of Settings say of this browser and of what its web
// monitor offers. How the panel opens, closes and changes its tab is
// sheet.ts's. A setting comes with the ticket that gives it something to do,
// and takes the place of the line that says it is not there yet.
import type { Setup } from "./messages";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** Says what `setup` told of this browser, or nothing of it once the web view is closed. */
export function settings(setup: Setup | undefined): void {
  element("browser-id").textContent = setup?.browser ?? "";
  element("browser-address").textContent = setup?.address ?? "";
  element("notifications-later").hidden = !setup?.notifications;
  element("notifications-off").hidden = setup?.notifications !== false;
}
