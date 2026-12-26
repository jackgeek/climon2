// Draws what a page shows that was left behind by an upgrade while it held
// text of its user's (resolution #1015, item 26; WLOSS-11 of the web monitor
// acceptance documents): that climon2 was upgraded, each text to be read and
// copied, and Reload. It stands in the place of the web view, so nothing of a
// session is on the page, however long it waits. When it is shown is decided
// in versions.ts.
import type { Held } from "./versions";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The field that shows `held`, under what the page calls it. */
function field({ name, text }: Held): HTMLElement {
  const label = document.createElement("label");
  const area = document.createElement("textarea");
  area.readOnly = true;
  area.value = text;
  label.append(name, area);
  return label;
}

/**
 * Shows `held`, of which there is at least one. The first has the keyboard,
 * and not Reload: a key that the user was typing as this came would press it,
 * and the text would be gone.
 */
export function waits(held: readonly Held[]): void {
  element("upgraded").hidden = false;
  element("upgraded-texts").replaceChildren(...held.map(field));
  element("upgraded-texts").querySelector("textarea")?.focus();
}
