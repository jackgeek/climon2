// WANN-01, WANN-02, WANN-04, WANN-05, WANN-07, WANN-09 and WANN-10 of the web monitor acceptance documents in the
// page's logic: which session the annotations drawer is on, and what it
// saves. Each expectation is written from those rows, from resolution #1138
// (items 5 to 9, 14 to 16, 19 to 22 and 32 to 39) and from the owner's decisions on #1455.
import { expect, test } from "bun:test";
import { Annotating, NOBODY } from "../src/annotating";
import type { Row } from "../src/messages";
import { row } from "./row";

// Its text is another party's, and loses what changes the direction of writing where it stands in a sentence.
const ERROR = { code: "unavailable", text: "Not\u202e conn\u2067ected\u200f" };

/** A drawer over a list of `a`, `b` and `c`, of which `a` is selected, and what it asked to be saved since that was last read. */
function drawer() {
  const rows = new Map<string, Row>(
    ["a", "b", "c"].map((session) => [session, row(session, { name: `name ${session}`, note: `note ${session}` })]),
  );
  const asked: [string, string, string | null][] = [];
  const said: string[] = [];
  const now = { selected: "a" as string | null, lost: false, wide: true, flashed: 0, id: 0 };
  const mine = new Annotating({
    thrown() {
      now.flashed += now.lost ? 1 : 0;
      return now.lost;
    },
    save(session, field, value) {
      asked.push([session, field, value]);
      now.id += 1;
      return now.id;
    },
    says: (text) => said.push(text),
  });
  const told = () => mine.told([...rows.values()], now.selected, now.lost, now.wide);
  told();
  return {
    mine,
    now,
    told,
    asked: () => asked.splice(0),
    /** What the user was told over the session since that was last read. */
    said: () => said.splice(0),
    opens(session: string, follows = session === now.selected) {
      mine.opens(rows.get(session) as Row, follows);
      told();
    },
    selects(session: string | null) {
      now.selected = session;
      told();
    },
    /** The list has `session` with `rest`, or no more. */
    lists(session: string, rest?: Partial<Row>) {
      if (rest) {
        rows.set(session, { ...(rows.get(session) ?? row(session)), ...rest });
      } else {
        rows.delete(session);
      }
      told();
    },
    /** The save `id` is answered, the last one if none is named. */
    answers(error: { code: string; text: string | null } | null = null, id = now.id) {
      mine.answered({ type: "result", id, error });
      told();
    },
    /** The session it is on, and its texts. */
    holds: () => [mine.row?.session, mine.value("name"), mine.value("note")],
  };
}

test("the drawer is closed, then on its session with what is stored, and then closed with nothing", () => {
  const { mine, opens, holds, asked } = drawer();
  expect([holds(), mine.barred, mine.says]).toEqual([[undefined, "", ""], undefined, ""]);
  opens("a");
  expect(holds()).toEqual(["a", "name a", "note a"]);
  expect([mine.changed("name"), mine.goes, mine.says]).toEqual([false, false, ""]);
  expect(mine.closes()).toBe(true);
  expect([holds(), asked()]).toEqual([[undefined, "", ""], []]);
  // What is not set is empty.
  const { lists, opens: again, holds: held } = drawer();
  lists("a", { name: null, note: null });
  again("a");
  expect(held()).toEqual(["a", "", ""]);
});

test("WANN-04: a field that was changed is saved when it is left, alone, and no other is", () => {
  const { mine, opens, asked, answers, lists } = drawer();
  opens("a");
  mine.saves("name");
  mine.types("name", "api");
  mine.saves("note");
  expect(asked()).toEqual([]);
  expect(mine.changed("name")).toBe(true);
  mine.saves("name");
  expect(asked()).toEqual([["a", "name", "api"]]);
  expect([mine.value("name"), mine.changed("name")]).toEqual(["api", false]);
  // It is saved once, and the row may say so after the answer or before.
  mine.saves("name");
  answers();
  expect(mine.value("name")).toBe("api");
  lists("a", { name: "api" });
  mine.saves("name");
  expect([mine.value("name"), asked()]).toEqual(["api", []]);
  mine.types("note", "");
  mine.saves("note");
  expect(asked()).toEqual([["a", "note", null]]);
  lists("a", { note: null });
  answers();
  expect([mine.value("note"), mine.changed("note"), mine.says]).toEqual(["", false, ""]);
});

test("WANN-04: a field that has its stored text again is not saved, and Revert gives it that", () => {
  const { mine, opens, asked } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.types("name", "name a");
  expect(mine.changed("name")).toBe(false);
  mine.types("name", "api");
  mine.types("note", "other");
  mine.reverts("name");
  expect([mine.value("name"), mine.changed("name"), mine.value("note")]).toEqual(["name a", false, "other"]);
  mine.saves("name");
  expect(asked()).toEqual([]);
});

test("a field that is changed again while it is saved is compared with what is being saved", () => {
  const { mine, opens, asked, answers } = drawer();
  opens("a");
  mine.types("name", "one");
  mine.saves("name");
  mine.types("name", "name a");
  expect(mine.changed("name")).toBe(true);
  mine.saves("name");
  expect(asked()).toEqual([["a", "name", "one"], ["a", "name", "name a"]]);
  // The answer to another request is none to these. The first comes to nothing, and the later one counts.
  answers(ERROR, 9);
  answers(ERROR, 1);
  expect([mine.value("name"), mine.changed("name"), mine.says]).toEqual(["name a", false, ""]);
  answers(null, 2);
  expect(mine.value("name")).toBe("name a");
  // Any other answer is not its own.
  answers(ERROR, 9);
  answers(ERROR, 2);
  expect(mine.says).toBe("");
});

test("WANN-04: closing saves every field that was changed, and the drawer goes once all is saved", () => {
  const { mine, opens, asked, answers, holds, told } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.types("note", "text");
  expect(mine.closes()).toBe(true);
  expect(asked()).toEqual([["a", "name", "api"], ["a", "note", "text"]]);
  expect([mine.goes, holds()]).toEqual([true, ["a", "api", "text"]]);
  // The answer to a request of another part of the page is none to these.
  answers(null, 9);
  answers(null, 1);
  told();
  expect([mine.goes, mine.row?.session]).toEqual([true, "a"]);
  answers(null, 2);
  expect([mine.goes, mine.row]).toEqual([false, undefined]);
});

test("WANN-02: the drawer follows the selection when all is saved, also to the one selected meanwhile", () => {
  const { mine, opens, selects, asked, answers, holds } = drawer();
  opens("a");
  selects("b");
  expect([holds(), asked()]).toEqual([["b", "name b", "note b"], []]);
  mine.types("note", "text");
  selects("c");
  expect([asked(), mine.goes, holds()]).toEqual([[["b", "note", "text"]], true, ["b", "name b", "text"]]);
  selects("a");
  answers();
  expect([holds(), mine.goes, asked()]).toEqual([["a", "name a", "note a"], false, []]);
});

test("WANN-02: after a save that failed the drawer stays with the draft and the error, and follows when the user has settled it", () => {
  for (const settles of ["reverts", "saves", "types back"]) {
    const { mine, opens, selects, asked, answers, holds, told } = drawer();
    opens("a");
    mine.types("name", "api");
    selects("b");
    answers(ERROR);
    told();
    expect([holds(), mine.goes, mine.changed("name")]).toEqual([["a", "api", "note a"], false, true]);
    expect(mine.says).toBe("Name not saved: Not connected");
    expect(asked()).toEqual([["a", "name", "api"]]);
    if (settles === "reverts") {
      mine.reverts("name");
    } else if (settles === "types back") {
      mine.types("name", "name a");
    } else {
      mine.saves("name");
      expect(asked()).toEqual([["a", "name", "api"]]);
      answers();
    }
    told();
    expect([holds(), mine.says]).toEqual([["b", "name b", "note b"], ""]);
  }
});

test("each field that was not saved says why, by the web monitor's words, and not for longer than that is so", () => {
  const { mine, opens, asked, answers } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.types("note", "text");
  mine.saves("name");
  mine.saves("note");
  answers({ code: "gone", text: null }, 1);
  answers({ code: "busy", text: null }, 2);
  expect(mine.says).toBe("Name not saved: Session no longer exists\nNote not saved");
  expect([mine.row?.session, mine.goes]).toEqual(["a", false]);
  asked();
  mine.saves("name");
  answers();
  expect(mine.says).toBe("Note not saved");
  mine.reverts("note");
  expect(mine.says).toBe("");
});

test("WANN-01: a drawer that was opened on a row closes when the keyboard leaves it, and one that follows stays", () => {
  const { mine, opens, selects, asked, answers, holds, lists } = drawer();
  opens("a");
  mine.left();
  expect(mine.row?.session).toBe("a");
  // It goes to the row, and selects nothing.
  opens("b");
  expect(holds()).toEqual(["b", "name b", "note b"]);
  selects("c");
  expect(holds()[0]).toBe("b");
  mine.types("note", "text");
  mine.left();
  expect(asked()).toEqual([["b", "note", "text"]]);
  // Another selection does not bring it back.
  selects("a");
  answers();
  expect(mine.row).toBeUndefined();
  // One whose session is gone has nothing to stay for.
  opens("b");
  lists("b");
  expect(mine.row).toBeUndefined();
});

test("a drawer that is opened again on its own session stays there, and goes by how it was opened last", () => {
  const { mine, opens, answers } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.closes();
  opens("a");
  expect(mine.goes).toBe(false);
  answers();
  expect([mine.row?.session, mine.value("name")]).toEqual(["a", "api"]);
  opens("a", false);
  mine.left();
  expect(mine.row).toBeUndefined();
});

test("a drawer goes to another row when what it had is saved", () => {
  const { mine, opens, asked, answers, holds } = drawer();
  opens("a");
  mine.types("name", "api");
  opens("b");
  expect([asked(), mine.goes, holds()[0]]).toEqual([[["a", "name", "api"]], true, "a"]);
  answers();
  expect(holds()).toEqual(["b", "name b", "note b"]);
});

test("a drawer whose session is gone follows the selection, and closes when there is none", () => {
  const { mine, opens, selects, lists, holds } = drawer();
  opens("a");
  lists("a");
  // The selection is to come.
  expect(holds()).toEqual(["a", "name a", "note a"]);
  selects("b");
  expect(holds()[0]).toBe("b");
  // One that is not listed yet is waited for.
  selects("d");
  expect(holds()[0]).toBe("b");
  selects(null);
  expect(mine.row).toBeUndefined();
});

test("what another client stored shows at once, also in place of a draft, and Revert gives that", () => {
  const { mine, opens, lists, holds, asked, answers } = drawer();
  opens("a");
  mine.types("name", "mine");
  mine.types("note", "mine");
  lists("a", { name: "theirs" });
  expect(holds()).toEqual(["a", "theirs", "mine"]);
  expect([mine.changed("name"), mine.changed("note")]).toEqual([false, true]);
  mine.saves("name");
  expect(asked()).toEqual([]);
  mine.types("name", "again");
  mine.reverts("name");
  expect(mine.value("name")).toBe("theirs");
  // Not in place of what is being saved after it, which wins. Another field gives way all the same.
  mine.saves("note");
  mine.types("name", "again");
  lists("a", { name: "newer" });
  expect(mine.value("name")).toBe("newer");
  mine.types("note", "later");
  lists("a", { note: "theirs" });
  expect(mine.value("note")).toBe("later");
  mine.reverts("note");
  expect(mine.value("note")).toBe("mine");
  answers();
  expect(mine.value("note")).toBe("mine");
});

test("what is typed after a save was answered is not lost to the row that says what was saved", () => {
  const { mine, opens, lists, answers } = drawer();
  opens("a");
  mine.types("name", "one");
  mine.saves("name");
  answers();
  mine.types("name", "two");
  lists("a", { name: "one" });
  expect([mine.value("name"), mine.changed("name")]).toEqual(["two", true]);
});

test("while the connection is lost nothing is saved, every draft stays, and the user is told", () => {
  const { mine, now, opens, told, asked, answers, holds } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.saves("name");
  mine.types("note", "text");
  mine.closes();
  expect(asked()).toHaveLength(2);
  now.lost = true;
  told();
  told();
  expect([holds(), mine.goes]).toEqual([["a", "api", "text"], false]);
  expect([mine.changed("name"), mine.changed("note")]).toEqual([true, true]);
  mine.saves("name");
  expect(now.flashed).toBe(1);
  expect([mine.closes(), now.flashed, asked()]).toEqual([false, 2, []]);
  // An answer of the connection that is gone is nobody's.
  answers(null, 1);
  expect(mine.changed("name")).toBe(true);
  // Nothing goes by itself when there is another.
  now.lost = false;
  told();
  expect([asked(), holds()]).toEqual([[], ["a", "api", "text"]]);
  mine.saves("name");
  expect(asked()).toEqual([["a", "name", "api"]]);
  mine.closes();
  answers(null, 4);
  answers(null, 3);
  expect(mine.row).toBeUndefined();
  // With nothing unsaved the drawer closes without a connection too.
  const other = drawer();
  other.opens("a");
  other.now.lost = true;
  other.mine.saves("name");
  expect([other.mine.closes(), other.now.flashed]).toEqual([true, 0]);
});

test("a drawer that forgets has nothing left, and hears no answer to what it asked", () => {
  const { mine, opens, answers, holds } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.saves("name");
  mine.types("note", "text");
  mine.forgets();
  expect(holds()).toEqual([undefined, "", ""]);
  answers(ERROR);
  expect([mine.says, holds()]).toEqual(["", [undefined, "", ""]]);
  // It opens and closes as before, and an error goes too.
  opens("a");
  expect([mine.closes(), mine.row]).toEqual([true, undefined]);
  opens("a");
  mine.types("name", "api");
  mine.saves("name");
  answers(ERROR);
  expect(mine.says).not.toBe("");
  mine.forgets();
  expect(mine.says).toBe("");
});

test("WANN-02: a drawer that is closed with a text to save does not follow the selection instead", () => {
  const { mine, opens, selects, asked, answers } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.closes();
  selects("b");
  expect(asked()).toEqual([["a", "name", "api"]]);
  answers();
  expect(mine.row).toBeUndefined();
});

test("WANN-07: a colour is saved as it is chosen, for the session of the drawer, and shows", () => {
  const { mine, opens, lists, asked, answers } = drawer();
  lists("b", { colour: "red" });
  expect(mine.colour).toBeNull();
  opens("b");
  expect([mine.colour, mine.recoloured]).toEqual(["red", false]);
  mine.chooses("blue");
  expect([asked(), mine.colour, mine.recoloured]).toEqual([[["b", "colour", "blue"]], "blue", true]);
  answers();
  lists("b", { colour: "cyan" });
  expect([mine.colour, mine.recoloured]).toEqual(["cyan", false]);
  mine.chooses(null);
  expect(asked()).toEqual([["b", "colour", null]]);
});

test("WANN-07: Revert chooses the colour from when the keyboard came to the picker, and nothing when that is chosen", () => {
  const { mine, opens, asked, answers } = drawer();
  opens("a");
  mine.recolours();
  expect(asked()).toEqual([]);
  mine.chooses("red");
  answers();
  mine.picks();
  expect(mine.recoloured).toBe(false);
  mine.chooses("blue");
  mine.recolours();
  // It waits as any choice does.
  expect([asked(), mine.colour]).toEqual([[["a", "colour", "red"], ["a", "colour", "blue"]], "red"]);
  answers();
  expect([asked(), mine.recoloured]).toEqual([[["a", "colour", "red"]], false]);
});

test("WANN-07: a drawer that is to go waits for every colour that was chosen, and takes no more", () => {
  for (const goes of ["closes", "follows"]) {
    const { mine, opens, selects, asked, answers } = drawer();
    opens("a");
    mine.chooses("red");
    mine.chooses("blue");
    if (goes === "closes") {
      expect(mine.closes()).toBe(true);
    } else {
      selects("b");
    }
    mine.chooses("green");
    expect([asked(), mine.goes, mine.colour]).toEqual([[["a", "colour", "red"]], true, "blue"]);
    answers();
    expect([asked(), mine.goes, mine.row?.session]).toEqual([[["a", "colour", "blue"]], true, "a"]);
    answers();
    expect([mine.goes, mine.row?.session, mine.colour]).toEqual([false, goes === "closes" ? undefined : "b", null]);
  }
});

test("WANN-07: why a colour was not saved stands beside the texts that were not, until the next choice", () => {
  const { mine, opens, asked, answers, said } = drawer();
  opens("a");
  mine.types("note", "text");
  mine.saves("note");
  answers(ERROR);
  mine.chooses("red");
  answers(ERROR);
  expect([mine.colour, mine.says]).toEqual([null, "Note not saved: Not connected\nColour not saved: Not connected"]);
  expect([said(), mine.changed("note")]).toEqual([[], true]);
  asked();
  mine.chooses("red");
  expect([mine.says, asked()]).toEqual(["Note not saved: Not connected", [["a", "colour", "red"]]]);
});

test("WANN-07: a colour that is not saved holds up no drawer that is to go, and the user is told whose it was", () => {
  const { mine, opens, selects, answers, said, asked } = drawer();
  opens("a");
  mine.chooses("red");
  mine.chooses("blue");
  selects("b");
  answers(ERROR);
  expect([mine.row?.session, mine.goes, mine.says]).toEqual(["b", false, ""]);
  expect(said()).toEqual(["Colour of name a not saved: Not connected"]);
  expect(asked()).toEqual([["a", "colour", "red"]]);
  // A text that was not saved keeps it all the same.
  mine.chooses("red");
  mine.types("name", "api");
  mine.closes();
  answers(ERROR, 2);
  answers(ERROR, 3);
  expect([mine.row?.session, mine.goes, mine.value("name")]).toEqual(["b", false, "api"]);
  expect(said()).toEqual(["Colour of name b not saved: Not connected"]);
});

test("WANN-07: while the connection is lost no colour can be chosen, and what was not answered is not chosen", () => {
  const { mine, now, opens, told, asked } = drawer();
  opens("a");
  mine.chooses("red");
  mine.chooses("blue");
  mine.closes();
  now.lost = true;
  told();
  expect([mine.colour, mine.goes, asked()]).toEqual([null, false, [["a", "colour", "red"]]]);
  mine.chooses("green");
  expect([mine.colour, now.flashed, asked()]).toEqual([null, 1, []]);
  // The colour that it is on is no choice, and nobody is told.
  mine.chooses(null);
  expect(now.flashed).toBe(1);
  // Nothing goes by itself when there is a connection again, and a colour can be chosen.
  now.lost = false;
  told();
  expect(asked()).toEqual([]);
  mine.chooses("green");
  expect(asked()).toEqual([["a", "colour", "green"]]);
});

test("a drawer that forgets has no colour left", () => {
  const { mine, opens, lists, answers } = drawer();
  lists("a", { colour: "red" });
  opens("a");
  mine.chooses("blue");
  mine.forgets();
  answers(ERROR);
  expect([mine.colour, mine.recoloured, mine.says]).toEqual([null, false, ""]);
});

test("WANN-08: in the phone layout it stays on its session whichever is selected, and goes when that one is gone", () => {
  const { mine, now, opens, selects, lists, holds, asked, answers } = drawer();
  now.wide = false;
  opens("a");
  mine.types("note", "draft");
  selects("b");
  selects(null);
  expect([holds(), asked()]).toEqual([["a", "name a", "draft"], []]);
  mine.saves("note");
  answers();
  lists("a", { note: "draft" });
  expect(holds()).toEqual(["a", "name a", "draft"]);
  lists("a");
  expect(holds()).toEqual([undefined, "", ""]);
  // One that was opened on the selected session goes with the selection again once it is a drawer.
  selects("b");
  opens("b");
  selects("c");
  expect(holds()[0]).toBe("b");
  now.wide = true;
  selects("c");
  expect(holds()[0]).toBe("c");
});

/** Whether each field is marked as not saved, and what the drawer says. */
const marks = (mine: Annotating) => [mine.marked("name"), mine.marked("note"), mine.says];
const WARNING = "Not saved. Close again discards it";
const GONE = "Session no longer exists";

test("WANN-09: a draft is marked while the connection is lost and after it, until it is saved or given up", () => {
  const { mine, now, opens, told, asked, answers } = drawer();
  opens("a");
  mine.types("name", "api");
  expect(marks(mine)).toEqual([false, false, ""]);
  now.lost = true;
  told();
  expect(marks(mine)).toEqual([true, false, ""]);
  // One that is typed meanwhile is marked too, and no field without one.
  mine.types("note", "text");
  told();
  expect(marks(mine)).toEqual([true, true, ""]);
  mine.types("note", "note a");
  told();
  expect(marks(mine)).toEqual([true, false, ""]);
  mine.types("note", "text");
  told();
  now.lost = false;
  told();
  expect([marks(mine), asked()]).toEqual([[true, true, ""], []]);
  // More text is as little saved.
  mine.types("name", "api 2");
  expect(mine.marked("name")).toBe(true);
  mine.saves("name");
  expect([marks(mine), asked()]).toEqual([[false, true, ""], [["a", "name", "api 2"]]]);
  answers();
  mine.reverts("note");
  expect(marks(mine)).toEqual([false, false, ""]);
  mine.types("name", "api 3");
  mine.types("note", "other");
  expect(marks(mine)).toEqual([false, false, ""]);
});

test("WANN-09: only a draft from when it could not be saved is marked", () => {
  const { mine, now, opens, told } = drawer();
  opens("a");
  now.lost = true;
  told();
  now.lost = false;
  told();
  mine.types("name", "api");
  told();
  expect(marks(mine)).toEqual([false, false, ""]);
  // Nor is one of a drawer that is opened after the loss.
  mine.forgets();
  now.lost = true;
  told();
  now.lost = false;
  opens("b");
  mine.types("name", "api");
  told();
  expect(marks(mine)).toEqual([false, false, ""]);
});

test("WANN-09: a draft whose save failed is marked, and one that is saved again is not", () => {
  const { mine, opens, told, answers } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.saves("name");
  expect(mine.marked("name")).toBe(false);
  answers(ERROR);
  told();
  expect(marks(mine)).toEqual([true, false, "Name not saved: Not connected"]);
  mine.saves("name");
  expect(mine.marked("name")).toBe(false);
  answers();
  expect(marks(mine)).toEqual([false, false, ""]);
});

test("WANN-09: a save that was not answered is done only if the stored value is the draft", () => {
  for (const { stored, value, marked } of [
    { stored: "api", value: "api", marked: false },
    { stored: "name a", value: "api", marked: true },
    { stored: "theirs", value: "api", marked: true },
  ]) {
    const { mine, now, opens, told, lists, asked } = drawer();
    opens("a");
    mine.types("name", "api");
    mine.saves("name");
    now.lost = true;
    told();
    expect([mine.value("name"), mine.marked("name")]).toEqual(["api", true]);
    now.lost = false;
    lists("a", { name: stored });
    expect([mine.value("name"), mine.marked("name"), mine.changed("name")]).toEqual([value, marked, marked]);
    // It is not sent again by itself.
    expect(asked()).toHaveLength(1);
    mine.reverts("name");
    expect(mine.value("name")).toBe(stored);
  }
});

test("WANN-09: a text that was changed back while a save of another waited is not lost to that save", () => {
  const { mine, now, opens, told, lists } = drawer();
  opens("a");
  mine.types("name", "one");
  mine.saves("name");
  mine.types("name", "name a");
  now.lost = true;
  told();
  told();
  expect([mine.value("name"), mine.marked("name")]).toEqual(["name a", true]);
  now.lost = false;
  lists("a", { name: "one" });
  expect([mine.value("name"), mine.marked("name")]).toEqual(["name a", true]);
});

test("WANN-09, WANN-05: what was stored elsewhere before the connection is back leaves the draft, and after that takes its place", () => {
  const { mine, now, opens, told, lists, holds, asked } = drawer();
  opens("a");
  mine.types("name", "mine");
  now.lost = true;
  told();
  now.lost = false;
  lists("a", { name: "theirs", note: "their note" });
  // A field without a draft has what is stored.
  expect([holds(), marks(mine), asked()]).toEqual([["a", "mine", "their note"], [true, false, ""], []]);
  lists("a", { name: "newer", note: "their note" });
  expect([holds(), marks(mine)]).toEqual([["a", "newer", "their note"], [false, false, ""]]);
});

test("WANN-09: closing with a draft that cannot be saved warns, and closing again discards it", () => {
  const { mine, now, opens, told, holds, asked } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.types("note", "text");
  now.lost = true;
  told();
  expect([mine.closes(), holds()]).toEqual([false, ["a", "api", "text"]]);
  told();
  expect(marks(mine)).toEqual([true, true, WARNING]);
  expect([mine.closes(), holds(), mine.says, asked()]).toEqual([true, [undefined, "", ""], "", []]);
  now.lost = false;
  opens("a");
  expect(holds()).toEqual(["a", "name a", "note a"]);
});

test("WANN-09: the warning counts for what the user saw, and not once they went on or it can be saved", () => {
  const goesOn: Record<string, (one: ReturnType<typeof drawer>) => void> = {
    "types more": ({ mine }) => mine.types("name", "api 2"),
    "gives another field up": ({ mine }) => mine.reverts("note"),
    "opens it again": ({ opens }) => opens("a"),
  };
  for (const [name, goes] of Object.entries(goesOn)) {
    const one = drawer();
    const { mine, now, opens, told } = one;
    opens("a");
    mine.types("name", "api");
    mine.types("note", "text");
    now.lost = true;
    told();
    mine.closes();
    goes(one);
    told();
    expect([name, mine.says, mine.closes(), mine.changed("name")]).toEqual([name, "", false, true]);
  }
  // Once the connection is back, closing saves.
  const { mine, now, opens, told, asked, answers } = drawer();
  opens("a");
  mine.types("name", "api");
  now.lost = true;
  told();
  mine.closes();
  now.lost = false;
  told();
  expect([marks(mine), asked()]).toEqual([[true, false, ""], []]);
  expect([mine.closes(), asked()]).toEqual([true, [["a", "name", "api"]]]);
  answers();
  expect(mine.session).toBeUndefined();
});

test("WANN-09: after closing did not save, the user is warned, and closing again discards what was not saved alone", () => {
  const { mine, opens, told, asked, answers, holds } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.types("note", "text");
  expect(mine.closes()).toBe(true);
  answers(ERROR, 1);
  told();
  expect(marks(mine)).toEqual([true, false, `Name not saved: Not connected\n${WARNING}`]);
  // The other save still waits, and the drawer waits for it.
  asked();
  expect([mine.closes(), mine.goes, asked(), holds()]).toEqual([true, true, [], ["a", "name a", "text"]]);
  answers(ERROR, 2);
  expect(marks(mine)).toEqual([false, true, `Note not saved: Not connected\n${WARNING}`]);
  expect([mine.closes(), mine.session]).toEqual([true, undefined]);
  // Leaving a field saves it again, and takes the warning back.
  opens("a");
  mine.types("name", "api");
  mine.closes();
  answers(ERROR, 3);
  mine.saves("name");
  expect(mine.says).not.toContain(WARNING);
  mine.closes();
  answers(ERROR, 4);
  expect(mine.says).toContain(WARNING);
  // So does what another client stored in its place.
  opens("b");
  answers(null, 5);
  mine.types("name", "api");
  mine.closes();
  answers(ERROR, 6);
  expect([mine.session, mine.says]).toEqual(["b", `Name not saved: Not connected\n${WARNING}`]);
});

test("WANN-05: another client's change takes the warning back with the draft", () => {
  const { mine, opens, lists, answers } = drawer();
  opens("a");
  mine.types("name", "api");
  mine.closes();
  answers(ERROR);
  lists("a", { name: "theirs" });
  expect([mine.value("name"), marks(mine)]).toEqual(["theirs", [false, false, ""]]);
});

test("WANN-09: only the user who closes the drawer is warned and discards", () => {
  const { mine, now, opens, selects, told, holds, answers } = drawer();
  opens("b");
  mine.types("name", "api");
  mine.left();
  answers(ERROR);
  expect(mine.says).toBe("Name not saved: Not connected");
  now.lost = true;
  told();
  for (const goes of [() => mine.left(), () => mine.leaves(), () => mine.left()]) {
    goes();
    told();
    expect([holds()[1], marks(mine)]).toEqual(["api", [true, false, "Name not saved: Not connected"]]);
  }
  // Nor does the user who goes to another session.
  const other = drawer();
  other.opens("a");
  other.mine.types("name", "api");
  other.selects("b");
  other.answers(ERROR);
  expect(other.mine.says).toBe("Name not saved: Not connected");
  selects("a");
  expect(holds()[0]).toBe("b");
});

test("WANN-09: with a draft from before the loss the drawer stays on its session, whichever is selected then, and sends nothing", () => {
  for (const selected of ["b", null]) {
    const { mine, now, opens, selects, asked, answers, holds, told } = drawer();
    opens("a");
    mine.types("name", "api");
    now.lost = true;
    told();
    now.lost = false;
    selects(selected);
    told();
    expect([holds()[0], mine.value("name"), asked()]).toEqual(["a", "api", []]);
    // Once it is saved the drawer goes with the selection.
    mine.saves("name");
    answers();
    expect(holds()[0]).toBe(selected ?? undefined);
  }
});

test("WANN-09: at ten minutes only the drafts are left, and which session they are of", () => {
  const { mine, now, opens, told, lists, holds, asked } = drawer();
  lists("a", { name: "name a", note: "note a", colour: "red" });
  opens("a");
  mine.types("name", "api");
  mine.saves("name");
  answersNothing(asked());
  now.lost = true;
  told();
  mine.closes();
  mine.empties();
  expect([mine.row, holds(), mine.colour]).toEqual([undefined, [undefined, "api", ""], null]);
  expect([mine.session, marks(mine)]).toEqual(["a", [true, false, ""]]);
  // It is as it was once the page is connected, and nothing was sent.
  now.lost = false;
  told();
  expect([holds(), marks(mine), asked()]).toEqual([["a", "api", "note a"], [true, false, ""], []]);
  expect(mine.colour).toBe("red");
  mine.reverts("name");
  expect(holds()).toEqual(["a", "name a", "note a"]);
});

/** Nothing answers what was `asked`. */
function answersNothing(asked: unknown[]): void {
  expect(asked).toHaveLength(1);
}

test("WANN-09: the emptied page's draft stays also where the stored value changed, and counts as saved where it is that", () => {
  for (const { name, left } of [{ name: "theirs", left: true }, { name: null, left: false }]) {
    const { mine, now, opens, told, lists } = drawer();
    opens("b", false);
    mine.types("name", "");
    now.lost = true;
    told();
    mine.empties();
    now.lost = false;
    lists("b", { name });
    expect([mine.value("name"), mine.marked("name"), mine.session]).toEqual(["", left, "b"]);
    // It is there for its row alone, as before.
    mine.left();
    mine.closes();
    expect(mine.goes).toBe(left);
  }
  // Without a draft nothing at all is left, and what was wrong before goes too.
  const { mine, opens, answers } = drawer();
  opens("a");
  mine.empties();
  expect([mine.session, mine.row]).toEqual([undefined, undefined]);
  opens("a");
  mine.types("name", "api");
  mine.saves("name");
  answers(ERROR);
  mine.empties();
  expect(marks(mine)).toEqual([true, false, ""]);
  mine.forgets();
  expect([mine.session, mine.value("name"), mine.changed("name")]).toEqual([undefined, "", false]);
});

test("WANN-10: with a draft the drawer of a session that is gone stays, read-only, until the user closes it", () => {
  for (const wide of [true, false]) {
    const { mine, now, opens, selects, lists, holds, asked, told } = drawer();
    now.wide = wide;
    opens("a");
    mine.types("note", "text");
    expect(mine.barred).toBeUndefined();
    lists("a");
    expect([holds(), mine.barred, marks(mine)]).toEqual([["a", "name a", "text"], GONE, [false, true, GONE]]);
    selects(null);
    selects("b");
    mine.saves("note");
    mine.left();
    mine.chooses("red");
    expect([holds(), asked(), mine.goes, now.flashed]).toEqual([["a", "name a", "text"], [], false, 0]);
    expect(mine.closes()).toBe(false);
    told();
    expect(mine.says).toBe(`${GONE}\n${WARNING}`);
    expect([mine.closes(), mine.session]).toEqual([true, undefined]);
  }
});

test("WANN-10: a warning from before the session was gone does not count for that", () => {
  const { mine, now, opens, lists, told, answers } = drawer();
  opens("a");
  mine.types("note", "text");
  mine.closes();
  answers(ERROR);
  lists("a");
  expect([mine.says, mine.closes(), mine.changed("note")]).toEqual([GONE, false, true]);
  now.lost = true;
  told();
  expect(mine.says).toContain(WARNING);
  now.lost = false;
  told();
  expect([mine.says, mine.closes(), mine.closes()]).toEqual([GONE, false, true]);
});

test("WANN-10: a save that waits as the session goes is a draft again when it fails, and is done when it does not", () => {
  for (const error of [{ code: "gone", text: null }, null]) {
    const { mine, opens, lists, selects, answers, holds, told } = drawer();
    opens("a");
    mine.types("note", "text");
    mine.saves("note");
    lists("a");
    selects("b");
    answers(error);
    told();
    expect([holds()[0], mine.says]).toEqual(error ? ["a", GONE] : ["b", ""]);
    expect(mine.marked("note")).toBe(error !== null);
  }
});

test("WANN-10: a session that is listed again can be edited again, and the draft is still there", () => {
  const { mine, opens, lists, asked, holds } = drawer();
  opens("a");
  mine.types("note", "text");
  lists("a");
  mine.closes();
  lists("a", { name: "name a", note: "theirs" });
  expect([holds(), mine.barred, marks(mine)]).toEqual([["a", "name a", "text"], undefined, [false, true, ""]]);
  expect(asked()).toEqual([]);
  expect([mine.closes(), asked()]).toEqual([true, [["a", "note", "text"]]]);
});

test("WANN-09: a session whose annotations cannot be changed says why, keeps a draft, and takes it again when they can", () => {
  const { mine, now, opens, lists, asked, holds } = drawer();
  opens("a");
  mine.types("name", "api");
  lists("a", { name: "name a", annotate: "Not connected" });
  expect([mine.barred, marks(mine)]).toEqual(["Not connected", [true, false, "Not connected"]]);
  mine.saves("name");
  mine.chooses("red");
  expect([asked(), now.flashed, mine.colour]).toEqual([[], 0, null]);
  // The web monitor may say nothing of the annotations until it is connected to the session.
  lists("a", { name: null, note: null, annotate: "Not connected" });
  lists("a", { name: "name a", note: "note a", annotate: null });
  expect([holds(), marks(mine)]).toEqual([["a", "api", "note a"], [true, false, ""]]);
  mine.saves("name");
  expect(asked()).toEqual([["a", "name", "api"]]);
  // Without a draft such a drawer closes at once.
  const other = drawer();
  other.lists("a", { annotate: "The session has ended" });
  other.opens("a");
  expect([other.mine.says, other.mine.closes(), other.mine.session]).toEqual(["The session has ended", true, undefined]);
});

test("WANN-10: a drawer that was on a session that is gone is on the next one with nothing of it", () => {
  const { mine, opens, lists, selects, asked, holds } = drawer();
  opens("a");
  lists("a");
  selects("b");
  expect([holds(), mine.barred]).toEqual([["b", "name b", "note b"], undefined]);
  mine.types("name", "api");
  mine.saves("name");
  expect(asked()).toEqual([["b", "name", "api"]]);
});

test("WANN-07: a colour that waited for its answer as the connection was lost was not saved, unless the session has it", () => {
  for (const { colour, says } of [{ colour: null, says: "Colour not saved" }, { colour: "blue", says: "" }]) {
    const { mine, now, opens, told, lists } = drawer();
    opens("a");
    mine.chooses("blue");
    now.lost = true;
    told();
    told();
    expect([mine.colour, mine.says]).toEqual([null, "Colour not saved"]);
    now.lost = false;
    lists("a", { name: "name a", note: "note a", colour });
    expect([mine.colour, mine.says]).toEqual([colour, says]);
  }
});

test("a drawer of nobody asks nothing and holds nothing", () => {
  const mine = new Annotating(NOBODY);
  expect(mine.says).toBe("");
  mine.types("name", "api");
  mine.saves("name");
  expect([mine.changed("name"), mine.says]).toEqual([true, ""]);
  expect([NOBODY.save("a", "name", null), NOBODY.says("")]).toEqual([0, undefined]);
});

test("WLOSS-11: every draft is held under the name of its field, until it is saved or given up", () => {
  const { mine, now, told, opens, answers } = drawer();
  expect(mine.held).toEqual([]);
  opens("a");
  expect(mine.held).toEqual([]);
  mine.types("note", "text");
  expect(mine.held).toEqual([{ name: "Note", text: "text" }]);
  // One that the user emptied is not saved either.
  mine.types("name", "");
  const both = [
    { name: "Name", text: "" },
    { name: "Note", text: "text" },
  ];
  expect(mine.held).toEqual(both);
  mine.reverts("name");
  mine.saves("note");
  answers();
  expect(mine.held).toEqual([]);
  // A save that the loss left without an answer is held again, also once the page is emptied.
  mine.types("note", "more");
  mine.saves("note");
  now.lost = true;
  told();
  expect(mine.held).toEqual([{ name: "Note", text: "more" }]);
  mine.empties();
  expect(mine.held).toEqual([{ name: "Note", text: "more" }]);
  mine.forgets();
  expect(mine.held).toEqual([]);
});
