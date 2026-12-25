// WTERM-08 and WLOSS-03 of the web monitor acceptance documents, in the
// page's logic: what the copy panel holds. Each expectation is written from
// those rows, from resolutions #1137 and #1143 (W5) and from AC5.
import { expect, test } from "bun:test";
import { Copying, readable } from "../src/copying";
import type { Selection } from "../src/messages";

/** What the copy panel holds, and what it asked for since that was last read. */
function copying() {
  const asked: string[] = [];
  const held = new Copying({
    takes: (session) => void asked.push(session),
    drops: () => void asked.push("drops"),
  });
  return { held, asked: () => asked.splice(0) };
}

const row = (text: string) => ({ text, wrapped: false });
const taken = (older: boolean, ...texts: string[]) => ({ rows: texts.map(row), older });
const TAKING = "Taking a snapshot…";

test("WTERM-08: a session can be read live and as its history, and nowhere else", () => {
  const selection = (view: Selection["view"]): Selection => ({
    type: "selection",
    session: "a",
    view,
    control: null,
    message: null,
    older_omitted: false,
  });
  const views = ["none", "live", "history", "placeholder", "empty", "too_large"] as const;
  expect(views.map((view) => readable(selection(view)))).toEqual([null, "a", "a", null, null, null]);
  expect(readable(undefined)).toBeNull();
});

test("WTERM-08: the panel takes a snapshot as it opens and another for Refresh, one at a time", () => {
  const { held, asked } = copying();
  expect([held.says, held.older]).toEqual(["This page shows no session that can be copied.", false]);
  held.shows(false, "a", false);
  held.takes();
  expect([asked(), held.armed]).toEqual([[], false]);
  held.shows(true, "a", false);
  held.shows(true, "a", false);
  held.takes();
  expect([asked(), held.says, held.armed, held.rows]).toEqual([["a"], TAKING, false, undefined]);
  held.came(taken(true, "one", "", "two", "", ""));
  expect([held.says, held.armed, held.older]).toEqual(["", true, true]);
  expect(held.rows).toEqual([row("one"), row(""), row("two")]);
  held.shows(true, "a", false);
  expect(asked()).toEqual([]);

  held.takes();
  expect([asked(), held.says]).toEqual([["a"], TAKING]);
  expect(held.rows).toHaveLength(3);
  held.came(taken(false, "", ""));
  expect([held.rows, held.older]).toEqual([[], false]);
  held.shows(true, "a", false);
  expect(asked()).toEqual([]);
});

test("WTERM-08: a refusal is told with its reason, and what was there stays", () => {
  const { held, asked } = copying();
  held.shows(true, "a", false);
  const said = ["no_room", "too_large", "busy", "unavailable"].map((refused) => {
    held.came({ refused });
    // It is not asked for again and again.
    held.shows(true, "a", false);
    expect(held.armed).toBe(true);
    return held.says;
  });
  expect(said).toEqual([
    "No snapshot was taken: the web monitor has no memory left for one.",
    "No snapshot was taken: the screen alone is over the limit.",
    "No snapshot was taken: another one is under way.",
    "No snapshot was taken: the session cannot be read now.",
  ]);
  expect(asked()).toEqual(["a"]);
  held.takes();
  expect([asked(), held.says]).toEqual([["a"], TAKING]);
  held.came(taken(false, "one"));
  held.takes();
  held.came({ refused: "no_room" });
  expect(held.rows).toEqual([row("one")]);
});

test("WTERM-08: nothing of a snapshot stays once the panel closes or its session is not the page's", () => {
  const { held, asked } = copying();
  held.shows(true, "a", false);
  held.came(taken(true, "one"));
  asked();
  held.shows(true, "b", false);
  expect([held.rows, held.older, asked(), held.says]).toEqual([undefined, false, ["b"], TAKING]);
  held.shows(true, null, false);
  expect([asked(), held.armed, held.says]).toEqual([["drops"], false, "This page shows no session that can be copied."]);
  held.shows(true, "a", false);
  held.came({ refused: "no_room" });
  asked();
  held.shows(false, "a", false);
  expect([asked(), held.says]).toEqual([[], "This page shows no session that can be copied."]);
  held.shows(true, "a", false);
  expect(asked()).toEqual(["a"]);
  held.shows(false, "a", false);
  expect(asked()).toEqual(["drops"]);
});

test("WLOSS-03: while the connection is lost the snapshot stays and no other is asked for", () => {
  const { held, asked } = copying();
  held.shows(true, "a", false);
  held.came(taken(false, "one"));
  asked();
  held.takes();
  held.shows(true, "a", true);
  held.takes();
  expect([asked(), held.armed]).toEqual([["a"], false]);
  expect([held.says, held.rows]).toEqual(["Not connected. Refresh works again once connected.", [row("one")]]);
  held.shows(true, "a", false);
  expect([asked(), held.armed, held.says]).toEqual([[], true, ""]);

  // One that was lost on its way, or not asked for, is asked for once connected.
  held.shows(false, "a", true);
  held.shows(true, "a", true);
  expect(asked()).toEqual([]);
  held.shows(true, "a", false);
  expect(asked()).toEqual(["a"]);
});
