// WUI-11 and WLOSS-04 of the web monitor acceptance documents, in the page's
// logic: what the composer holds, and what of it is inserted. Each
// expectation is written from those rows and from resolutions #241
// ("Composer") and #1015 (item 10), and the number of earlier inserts from
// climon 1, whose composer it is (`MAX_COMPOSE_HISTORY`).
import { expect, test } from "bun:test";
import { Composer, waiting } from "../src/composer";

/** A composer over the session `session`, and what was inserted from it since that was last read. */
function composer(session: string | null = "a") {
  const sent: string[] = [];
  const made = new Composer();
  made.shows(session);
  return {
    composer: made,
    sent: () => sent.splice(0),
    /** The user writes `text` and inserts it. */
    inserts(text: string) {
      made.writes(text);
      const goes = made.inserts(() => true);
      expect(goes).toBeDefined();
      sent.push(goes as string);
    },
  };
}

/** What the field shows, and whether Back and Forward lead anywhere. */
const seen = (made: Composer) => [made.text, made.leads(1), made.leads(-1)];

test("WUI-11: Insert sends the text as it is, with no line end after it, and empties the field", () => {
  const { composer: made, sent, inserts } = composer();
  expect(seen(made)).toEqual(["", false, false]);
  for (const [text, goes] of [
    ["one\n\n  two\n three", "one\n\n  two\n three"],
    ["ls\n", "ls"],
    ["\nls\r\n\n\r", "\nls"],
    ["ends in a blank \n ", "ends in a blank \n "],
  ]) {
    inserts(text);
    expect(sent()).toEqual([goes]);
    expect(made.text).toBe("");
  }
});

test("WUI-11: with nothing to insert nothing is remembered, and the composer is done", () => {
  for (const text of ["", "\n", "\r\n\n"]) {
    const { composer: made } = composer();
    made.writes(text);
    // Also while the session takes nothing.
    expect(made.inserts(() => false)).toBe("");
    expect(seen(made)).toEqual(["", false, false]);
  }
});

test("WUI-11: a text that the session does not take stays, and is no earlier insert", () => {
  const { composer: made } = composer();
  made.writes("kept\n");
  const asked: string[] = [];
  const takes = (text: string) => {
    asked.push(text);
    return false;
  };
  expect(made.inserts(takes)).toBeUndefined();
  // It is asked of what would go.
  expect(asked).toEqual(["kept"]);
  expect(seen(made)).toEqual(["kept\n", false, false]);
});

test("WUI-11: Back and Forward go through the earlier inserts, and past the newest to the draft", () => {
  const { composer: made, inserts } = composer();
  inserts("first");
  inserts("second");
  made.writes("draft");
  expect(seen(made)).toEqual(["draft", true, false]);
  made.moves(1);
  expect(seen(made)).toEqual(["second", true, true]);
  made.moves(1);
  expect(seen(made)).toEqual(["first", false, true]);
  made.moves(1);
  expect(seen(made)).toEqual(["first", false, true]);
  made.moves(-1);
  made.moves(-1);
  expect(seen(made)).toEqual(["draft", true, false]);
  made.moves(-1);
  expect(seen(made)).toEqual(["draft", true, false]);
});

test("WUI-11: an earlier insert that is changed loses nothing: not the change, the draft, nor what was inserted", () => {
  const { composer: made, sent, inserts } = composer();
  inserts("first");
  inserts("second");
  sent();
  made.writes("draft");
  made.moves(1);
  made.writes("second, changed");
  made.moves(1);
  expect(made.text).toBe("first");
  made.moves(-1);
  expect(made.text).toBe("second, changed");
  inserts("second, changed again");
  expect(sent()).toEqual(["second, changed again"]);
  // The draft was set aside and is there again, and the insert is the newest.
  expect(seen(made)).toEqual(["draft", true, false]);
  const back = [1, 2, 3].map(() => {
    made.moves(1);
    return made.text;
  });
  expect(back).toEqual(["second, changed again", "second", "first"]);
});

test("WUI-11: a text that is inserted again is remembered once, as the newest", () => {
  const { composer: made, inserts } = composer();
  for (const text of ["one", "two", "one\n"]) {
    inserts(text);
  }
  made.moves(1);
  expect(seen(made)).toEqual(["one", true, true]);
  made.moves(1);
  expect(seen(made)).toEqual(["two", false, true]);
});

test("WUI-11: the 50 newest inserts of a session are remembered", () => {
  const { composer: made, inserts } = composer();
  for (let number = 1; number <= 51; number += 1) {
    inserts(`insert ${number}`);
  }
  let steps = 0;
  while (made.leads(1) && steps < 100) {
    made.moves(1);
    steps += 1;
  }
  expect([steps, made.text]).toEqual([50, "insert 2"]);
});

test("WUI-11: each session has its own earlier inserts, and the draft is the page's", () => {
  const { composer: made, inserts } = composer("a");
  inserts("for a");
  made.writes("draft");
  made.moves(1);
  made.shows("b");
  expect(seen(made)).toEqual(["draft", false, false]);
  inserts("for b");
  made.writes("another draft");
  made.moves(1);
  expect(seen(made)).toEqual(["for b", false, true]);
  // Where the user was in the inserts of the other session is as they left it.
  made.shows("a");
  expect(seen(made)).toEqual(["for a", false, true]);
  made.moves(-1);
  expect(made.text).toBe("another draft");
  // With no session there is only the draft.
  made.shows(null);
  expect(seen(made)).toEqual(["another draft", false, false]);
  made.moves(1);
  made.writes("written for none");
  made.shows("b");
  expect(made.text).toBe("for b");
  made.moves(-1);
  expect(made.text).toBe("written for none");
});

test("WLOSS-11: what was written and not inserted is held, of every session, and nothing else is", () => {
  const { composer: made, inserts } = composer();
  expect(made.held).toEqual([]);
  // Line ends alone would insert nothing.
  made.writes("\n\r\n");
  expect(made.held).toEqual([]);
  inserts("first");
  inserts("second");
  expect(made.held).toEqual([]);
  made.writes("draft\n");
  expect(made.held).toEqual(["draft\n"]);
  // To look at an earlier insert changes nothing of it.
  made.moves(1);
  expect(made.held).toEqual(["draft\n"]);
  made.writes("second, changed");
  made.shows("b");
  expect(made.held).toEqual(["draft\n", "second, changed"]);
  made.shows("a");
  made.writes("");
  expect(made.held).toEqual(["draft\n"]);
  made.writes("third");
  made.inserts(() => true);
  expect(made.held).toEqual(["draft\n"]);
  made.forgets();
  expect(made.held).toEqual([]);
});

test("nothing is left of what it held once it is forgotten", () => {
  const { composer: made, inserts } = composer();
  inserts("insert");
  made.writes("draft");
  made.forgets();
  expect(seen(made)).toEqual(["", false, false]);
  made.shows("a");
  expect(seen(made)).toEqual(["", false, false]);
});

test("WLOSS-04: what stands in the way of an insert is said, a lost connection first", () => {
  expect(waiting({ lost: false, drives: true })).toBe("");
  const lost = "Not connected. The text is kept; Insert works again once connected.";
  expect(waiting({ lost: true, drives: true })).toBe(lost);
  expect(waiting({ lost: true, drives: false })).toBe(lost);
  expect(waiting({ lost: false, drives: false })).toBe(
    "This page cannot type into the session now. The text is kept; Insert works again once it can.",
  );
});
