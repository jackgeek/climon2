// WLIM-06 of the web monitor acceptance documents, in the page's logic: when
// the page shows that its session is too large, and what it says there. Each
// expectation is written from the web view protocol's page for `selection`.
import { expect, test } from "bun:test";
import type { Selection } from "../src/messages";
import { tooLarge } from "../src/too-large";

const WORDS = "This session's screen is too large to show here";

function selection(rest: Partial<Selection> = {}): Selection {
  const refused = { session: "b/a", view: "too_large", control: "controlling" } as const;
  return { type: "selection", ...refused, message: WORDS, older_omitted: false, ...rest };
}

test("WLIM-06: a session that is too large is said to be, with the web monitor's words, and no other is", () => {
  expect(tooLarge(selection())).toEqual({ says: WORDS });
  expect(tooLarge(selection({ message: null }))).toEqual({ says: "" });
  for (const view of ["none", "live", "history", "placeholder", "empty"] as const) {
    expect(tooLarge(selection({ view }))).toBeUndefined();
  }
  expect(tooLarge(undefined)).toBeUndefined();
});
