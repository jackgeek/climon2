// The areas of the page that the keyboard goes round (WACC-03 of the web
// monitor acceptance documents; resolution #1139, item 39): the session, and
// after it what lies around it, in the agreed order. From the last one the
// keyboard comes back to the session, and from the first one backwards too.
//
// The annotations sheet of the phone layout is a panel, and no area there.
// On a touch device the wide layout has the key row too. Its buttons are for
// a finger, and Tab reaches them, but it is no area there.

export type Area = "sidebar" | "header" | "annotations" | "strip" | "keyRow";

const WIDE: readonly Area[] = ["sidebar", "header", "annotations"];
const PHONE: readonly Area[] = ["strip", "keyRow"];

/** The areas around the session in the `wide` layout or the other, in their order, of which some may not show. */
export function around(wide: boolean): readonly Area[] {
  return wide ? WIDE : PHONE;
}

/**
 * Where Focus next area (`by` 1) and Focus previous area (-1) lead from the
 * area `at` among those that `show`, in their order, or from the session,
 * which is none. None is the session. Both leave that for the first area.
 */
export function crossed(show: readonly Area[], at: Area | undefined, by: 1 | -1): Area | undefined {
  return at === undefined ? show[0] : show[show.indexOf(at) + by];
}
