// The panels of the page, for the tests that go through all of them.

/** A panel by its name, which is its title in the wide layout and its tab in the phone layout, and what it `shows`. */
export type Panel = { name: string; shows: string };

/** The panels there are. A ticket that adds a panel or fills one changes this list. */
export const PANELS: readonly Panel[] = [
  { name: "Sessions", shows: "#search" },
  // The palette is #1396's, and the key bindings screen #1395's.
  { name: "Commands", shows: "text=Commands cannot be run from this page yet." },
  { name: "Keys", shows: "text=The key bindings are not shown on this page yet." },
];
