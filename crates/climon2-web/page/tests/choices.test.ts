// The page's side of `preferences` and `preference_set`, from their pages of
// the web view protocol.
import { expect, test } from "bun:test";
import { choices, preferences } from "./preferences";

const NOT_SAVED = { code: "not_saved", text: "Permission denied (os error 13)" };

test("a choice holds at once and is asked for once", () => {
  const { choices: mine, asked } = choices();
  expect(mine.now.sidebar).toBe("expanded");
  mine.choose("sidebar", "collapsed");
  mine.choose("sidebar", "collapsed");
  mine.choose("sidebar_width", 250);
  expect(mine.now).toMatchObject({ sidebar: "collapsed", sidebar_width: 250, bell: false });
  expect(asked()).toEqual([["sidebar", "collapsed"]]);
  mine.choose("sidebar", "expanded");
  expect(mine.now.sidebar).toBe("expanded");
  expect(asked()).toEqual([["sidebar", "expanded"]]);
});

test("another web view's choice does not undo one that is under way", () => {
  const { choices: mine } = choices();
  mine.choose("sidebar", "closed");
  mine.tells(preferences({ sidebar_width: 400 }));
  expect(mine.now).toMatchObject({ sidebar: "closed", sidebar_width: 400 });
  // Answered, it is what the web monitor has, until that tells another.
  mine.answered({ type: "result", id: 1, error: null });
  expect(mine.now).toMatchObject({ sidebar: "closed", sidebar_width: 400 });
  mine.tells(preferences({ sidebar: "collapsed" }));
  expect(mine.now).toMatchObject({ sidebar: "collapsed", sidebar_width: 250 });
});

test("an answer settles its own choice alone, and one that was not saved holds too", () => {
  const { choices: mine } = choices();
  mine.choose("sidebar", "closed");
  mine.choose("drawers_hidden", true);
  mine.answered({ type: "result", id: 1, error: NOT_SAVED });
  mine.answered({ type: "result", id: 9, error: null });
  expect(mine.now).toMatchObject({ sidebar: "closed", drawers_hidden: true });
  // The first is the web monitor's to tell now. The second is still under way.
  mine.tells(preferences({ sidebar: "collapsed" }));
  expect(mine.now).toMatchObject({ sidebar: "collapsed", drawers_hidden: true });
});

test("WPREF-03: the web view that made a choice is told why it was not saved, once", () => {
  const { choices: mine, asked } = choices();
  mine.choose("sidebar", "closed");
  mine.choose("drawers_hidden", true);
  const answered = (id: number, error: typeof NOT_SAVED | null) => mine.answered({ type: "result", id, error });
  // The answer to another request, such as a paste, is not of a choice.
  expect(answered(9, NOT_SAVED)).toBeUndefined();
  expect(answered(1, NOT_SAVED)).toBe("Could not save preferences: Permission denied (os error 13)");
  expect(answered(1, NOT_SAVED)).toBeUndefined();
  expect(answered(2, null)).toBeUndefined();
  expect(mine.now).toMatchObject({ sidebar: "closed", drawers_hidden: true });
  expect(asked().length).toBe(2);
});

test("wloss_03: what was chosen on a lost connection gives way to what the next one tells", () => {
  const { choices: mine, asked } = choices();
  mine.choose("sidebar", "closed");
  mine.choose("font_size_wide", 20);
  asked();
  mine.renews(preferences({ sidebar_width: 400 }));
  expect(mine.now).toMatchObject({ sidebar: "expanded", font_size_wide: 13, sidebar_width: 400 });
  // An answer on the new connection is to a request of its own, though it
  // may have the number of an older one.
  mine.answered({ type: "result", id: 1, error: null });
  expect(mine.now.sidebar).toBe("expanded");
  expect(asked()).toEqual([]);
});
