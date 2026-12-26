// What Tab reaches of the page, for the parts of it that go round their
// controls by themselves: the panel on top (sheet.ts), and the page around
// the session (whereabouts.ts).

/** What may have the keyboard, of which some cannot be reached with Tab. */
const CONTROLS = "a[href], button, input, select, textarea, [tabindex]";

/** The controls that Tab reaches, in their order, of those that are `among` them. */
export function stops(among: (one: HTMLElement) => boolean): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>(CONTROLS)].filter(
    (one) => among(one) && one.tabIndex >= 0 && !one.matches(":disabled") && one.getClientRects().length > 0,
  );
}
