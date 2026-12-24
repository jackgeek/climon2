// WTERM-04 of the web monitor acceptance documents, in the page's logic:
// what the page draws, acknowledges and sends, with a screen that does what
// it is asked when the test says so. Each expectation is written from the
// web view protocol's pages.
import { expect, test } from "bun:test";
import type { Selection, Show } from "../src/messages";
import { Showing } from "../src/showing";
import { KEYS, POINTER } from "../src/typed";

/** A web view's session, what it sent, and its screen. */
function view() {
  const sent: unknown[] = [];
  const asked: string[] = [];
  const waiting: (() => void)[] = [];
  const screen = {
    begin(columns: number, rows: number, begun: () => void) {
      asked.push(`begin ${columns}x${rows}`);
      waiting.push(begun);
    },
    draw(bytes: Uint8Array, drawn: () => void) {
      asked.push(`draw ${bytes.length}`);
      waiting.push(drawn);
    },
    blank: () => asked.push("blank"),
  };
  const showing = new Showing(
    (message) => sent.push(typeof message === "string" ? JSON.parse(message) : [...message]),
    screen,
  );
  return {
    showing,
    /** What was sent, and what the screen was asked, since this was last read. */
    sent: () => sent.splice(0),
    asked: () => asked.splice(0),
    /** The screen does the next `count` things it was asked, or all of them. */
    does(count = waiting.length) {
      for (const done of waiting.splice(0, count)) {
        done();
      }
    },
  };
}

function show(restoration: number, session = "a"): Show {
  return { type: "show", restoration, session, columns: 80, rows: 24 };
}

function selection(session: string | null, view: Selection["view"] = "live"): Selection {
  return {
    type: "selection",
    session,
    view,
    control: "controlling",
    message: null,
    older_omitted: false,
  };
}

const input = Uint8Array.of(0x61);

function ack(restoration: number, bytes: number) {
  return { type: "ack", restoration, bytes };
}

test("a chosen session is asked for with a number that rises", () => {
  const { showing, sent, asked } = view();
  showing.select("a");
  showing.select("b/a");
  showing.told({ type: "result", id: 1, error: { code: "gone", text: null } });
  expect(sent()).toEqual([
    { type: "session_select", id: 1, session: "a" },
    { type: "session_select", id: 2, session: "b/a" },
  ]);
  expect(asked()).toEqual([]);
});

test("a show is acknowledged once it has begun, and each part once it is drawn, with all before it", () => {
  const { showing, sent, asked, does } = view();
  // Nothing may come, and nothing can be typed on, before the first show.
  expect(showing.bytes(input)).toBe(false);
  showing.typed(KEYS, input);
  expect(asked()).toEqual([]);
  showing.told(selection("a"));
  showing.told(show(7));
  expect(showing.bytes(new Uint8Array(100))).toBe(true);
  expect(showing.bytes(new Uint8Array(20))).toBe(true);
  expect(asked()).toEqual(["begin 80x24", "draw 100", "draw 20"]);
  expect(sent()).toEqual([]);
  does(1);
  expect(sent()).toEqual([ack(7, 0)]);
  does(1);
  expect(sent()).toEqual([ack(7, 100)]);
  showing.bytes(new Uint8Array(3));
  does();
  expect(sent()).toEqual([ack(7, 120), ack(7, 123)]);
});

test("input names the picture that is seen, not the latest show", () => {
  const { showing, sent, does } = view();
  showing.told(selection("a"));
  showing.told(show(1));
  // The screen shows no session yet.
  showing.typed(KEYS, input);
  expect(sent()).toEqual([]);
  does();
  showing.typed(KEYS, input);
  expect(sent()).toEqual([ack(1, 0), [0, 0, 0, 1, 0, 0x61]]);
  showing.told(show(2));
  showing.bytes(new Uint8Array(5));
  showing.typed(POINTER, input);
  expect(sent()).toEqual([[0, 0, 0, 1, 1, 0x61]]);
  // The new picture has begun, and is not whole: the web monitor decides.
  does(1);
  showing.typed(KEYS, input);
  expect(sent()).toEqual([ack(2, 0), [0, 0, 0, 2, 0, 0x61]]);
});

test("what was drawn of an earlier show is not acknowledged after a later one", () => {
  const { showing, sent, does } = view();
  showing.told(selection("a"));
  showing.told(show(1));
  showing.bytes(new Uint8Array(100));
  showing.told(show(2));
  showing.bytes(new Uint8Array(4));
  does();
  expect(sent()).toEqual([ack(2, 0), ack(2, 4)]);
});

test("a picture that is no longer the live session's is gone, and takes no input", () => {
  const others = [
    selection("b"),
    selection(null, "none"),
    selection("a", "placeholder"),
    selection("a", "history"),
  ];
  for (const other of others) {
    const { showing, sent, asked, does } = view();
    showing.told(other);
    expect(asked()).toEqual([]);
    showing.told(selection("a"));
    showing.told(show(1));
    showing.bytes(new Uint8Array(6));
    does(1);
    // The same session, in another control state, is still drawn.
    showing.told({ ...selection("a"), control: "restoring" });
    expect(asked()).toEqual(["begin 80x24", "draw 6"]);
    expect(sent()).toEqual([ack(1, 0)]);
    showing.told(other);
    showing.told(other);
    expect(asked()).toEqual(["blank"]);
    showing.typed(KEYS, input);
    // What was on its way still may come. None of it is drawn, and all of
    // it is acknowledged in its turn: the web monitor may wait for that.
    expect(showing.bytes(new Uint8Array(9))).toBe(true);
    expect(asked()).toEqual(["draw 0"]);
    does();
    expect(sent()).toEqual([ack(1, 6), ack(1, 15)]);
    showing.told(selection("a"));
    showing.told(show(2));
    does();
    showing.typed(KEYS, input);
    expect(asked()).toEqual(["begin 80x24"]);
    expect(sent()).toEqual([ack(2, 0), [0, 0, 0, 2, 0, 0x61]]);
  }
});

test("a show that is over before it began takes no input", () => {
  const { showing, sent, does } = view();
  showing.told(selection("a"));
  showing.told(show(1));
  showing.told(selection("b"));
  does();
  showing.typed(KEYS, input);
  expect(sent()).toEqual([ack(1, 0)]);
});

test("a paste is a request for the picture that is seen, and none where no session is", () => {
  const { showing, sent, does } = view();
  showing.pasted("early");
  showing.told(selection("a"));
  showing.told(show(1));
  showing.pasted("early");
  expect(sent()).toEqual([]);
  does();
  showing.select("a");
  showing.told(show(2, "a"));
  showing.pasted("one");
  showing.pasted("two");
  const paste = (id: number, text: string) => [
    { type: "paste", id, session: "a", restoration: 1 },
    { type: "part", id, number: 0, text, last: true },
  ];
  expect(sent()).toEqual([
    ack(1, 0),
    { type: "session_select", id: 1, session: "a" },
    ...paste(2, "one"),
    ...paste(3, "two"),
  ]);
  does();
  expect(sent()).toEqual([ack(2, 0)]);
  showing.told(selection("b"));
  showing.pasted("late");
  expect(sent()).toEqual([]);
});
