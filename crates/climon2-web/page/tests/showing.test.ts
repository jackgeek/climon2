// WTERM-04 of the web monitor acceptance documents, in the page's logic:
// what the page draws, acknowledges and sends, with a screen that does what
// it is asked when the test says so. Each expectation is written from the
// web view protocol's pages.
import { expect, test } from "bun:test";
import type { Selection, Show } from "../src/messages";
import { Showing } from "../src/showing";
import { KEYS, POINTER } from "../src/typed";

/** A web view's session, what it sent, and its screen, which still has the picture of a lost connection when it is `stale`, and is too `small` for a session or not. */
function view(stale?: boolean, small?: boolean) {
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
    freeze(frozen: boolean) {
      if (frozen !== screen.frozen) {
        screen.frozen = frozen;
        asked.push(frozen ? "freeze" : "thaw");
      }
    },
    frozen: stale ?? false,
  };
  /** Whether a paste is under way, and what was pasted. */
  const pasting = {
    under: false,
    types: () => !pasting.under,
    pastes: (seen: object, text: string) => sent.push({ ...seen, text }),
  };
  const showing = new Showing(
    (message) => sent.push(typeof message === "string" ? JSON.parse(message) : [...message]),
    screen,
    pasting,
    stale,
    small,
  );
  return {
    showing,
    pasting,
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
    selection("a", "empty"),
    selection("a", "too_large"),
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

test("a paste is for the picture that is seen, and none where no session is", () => {
  const { showing, sent, does } = view();
  showing.pasted("early");
  showing.told(selection("a"));
  showing.told(show(1));
  showing.pasted("early");
  expect(sent()).toEqual([]);
  does();
  showing.told(show(2, "a"));
  showing.pasted("one");
  showing.pasted("two");
  const paste = (text: string) => ({ session: "a", restoration: 1, text });
  expect(sent()).toEqual([
    ack(1, 0),
    paste("one"),
    paste("two"),
  ]);
  does();
  expect(sent()).toEqual([ack(2, 0)]);
  showing.told(selection("b"));
  showing.pasted("late");
  expect(sent()).toEqual([]);
});

test("WLOSS-04: a session is driven while its live picture is on the screen, and at no other time", () => {
  for (const stale of [false, true]) {
    const { showing, does } = view(stale);
    expect(showing.drives).toBe(false);
    showing.told(selection("a"));
    showing.told(show(1));
    expect(showing.drives).toBe(false);
    does();
    expect(showing.drives).toBe(true);
    // Another size of it is still to be drawn.
    showing.told(show(2));
    expect(showing.drives).toBe(true);
    does();
    for (const next of [selection("a", "placeholder"), selection("a", "history"), selection("b"), selection(null, "none")]) {
      const other = view(stale);
      other.showing.told(selection("a"));
      other.showing.told(show(1));
      other.does();
      other.showing.told(next);
      expect(other.showing.drives).toBe(false);
    }
  }
});

test("WTERM-06: what is typed in the middle of a paste goes nowhere", () => {
  const { showing, pasting, sent, does } = view();
  showing.told(selection("a"));
  showing.told(show(1));
  does();
  sent();
  pasting.under = true;
  showing.typed(KEYS, input);
  expect(sent()).toEqual([]);
  pasting.under = false;
  showing.typed(KEYS, input);
  expect(sent()).toEqual([[0, 0, 0, 1, 0, 0x61]]);
});

test("Ctrl+Break is sent where a key is, with the picture that is seen, and is not kept where none is", () => {
  const { showing, pasting, sent, does } = view(true);
  const drops = () => {
    showing.breaks();
    expect(sent()).toEqual([]);
  };
  drops();
  showing.told(selection("a"));
  showing.told(show(1));
  drops();
  does();
  expect(sent()).toEqual([ack(1, 0)]);
  showing.typed(KEYS, input);
  showing.breaks();
  showing.typed(KEYS, input);
  const typed = [0, 0, 0, 1, 0, 0x61];
  expect(sent()).toEqual([typed, { type: "break", restoration: 1 }, typed]);
  // The screen still shows the picture before this one.
  showing.told(show(2));
  showing.breaks();
  expect(sent()).toEqual([{ type: "break", restoration: 1 }]);
  does();
  sent();
  pasting.under = true;
  drops();
  pasting.under = false;
  showing.fits(false);
  drops();
  showing.fits(true);
  showing.told(selection("a", "history"));
  drops();
  showing.told(selection("a", "placeholder"));
  drops();
  // Nothing of it comes later.
  showing.told(selection("a"));
  showing.told(show(3));
  does();
  expect(sent()).toEqual([ack(3, 0)]);
});

test("the picture of a session stays as its history, on which nothing is typed", () => {
  const { showing, sent, asked, does } = view();
  showing.told(selection("a"));
  showing.told(show(1));
  does();
  showing.typed(KEYS, input);
  sent();
  asked();
  showing.told(selection("a", "history"));
  // It stays when the words over it change.
  showing.told(selection("a", "history"));
  expect(asked()).toEqual(["freeze"]);
  // What still comes of it is drawn.
  showing.bytes(new Uint8Array(3));
  does();
  expect(asked()).toEqual(["draw 3"]);
  expect(sent()).toEqual([ack(1, 3)]);
  showing.typed(KEYS, input);
  showing.typed(POINTER, input);
  showing.pasted("text");
  expect(sent()).toEqual([]);
});

test("history that is shown anew takes no input either", () => {
  const { showing, sent, asked, does } = view();
  showing.told(selection("a", "history"));
  showing.told(show(1));
  does();
  expect(asked()).toEqual(["freeze", "begin 80x24"]);
  expect(sent()).toEqual([ack(1, 0)]);
  showing.typed(KEYS, input);
  showing.pasted("text");
  expect(sent()).toEqual([]);
});

test("history goes once its session is live again, is shown elsewhere, or another is selected", () => {
  for (const next of [
    selection("a"),
    selection("a", "placeholder"),
    selection("a", "empty"),
    selection("a", "too_large"),
    selection("b", "history"),
    selection(null, "none"),
  ]) {
    for (const first of ["live", "history"] as const) {
      const { showing, sent, asked, does } = view();
      showing.told(selection("a", first));
      showing.told(show(1));
      showing.told(selection("a", "history"));
      does();
      asked();
      sent();
      showing.told(next);
      expect(asked()).toEqual(next.view === "history" ? ["blank"] : ["thaw", "blank"]);
      showing.typed(KEYS, input);
      expect(sent()).toEqual([]);
      // The live session that is shown then takes input again.
      showing.told(selection("a"));
      showing.told(show(2));
      does();
      sent();
      showing.typed(KEYS, input);
      expect(sent()).toEqual([[0, 0, 0, 2, 0, 0x61]]);
    }
  }
});

test("wloss_03: after a lost connection the terminal takes input again with the first picture of the new one", () => {
  const { showing, sent, asked, does } = view(true);
  showing.told(selection(null, "none"));
  showing.told(selection("a"));
  showing.told(show(1));
  expect(asked()).toEqual(["begin 80x24"]);
  showing.typed(KEYS, input);
  showing.pasted("text");
  expect(sent()).toEqual([]);
  does();
  expect(asked()).toEqual(["thaw"]);
  expect(sent()).toEqual([ack(1, 0)]);
  showing.typed(KEYS, input);
  expect(sent()).toEqual([[0, 0, 0, 1, 0, 0x61]]);
  // From then on it is as with any connection.
  showing.told(selection("b"));
  showing.told(show(2, "b"));
  expect(asked()).toEqual(["blank", "begin 80x24"]);
});

test("wloss_03: a new connection that shows history leaves the terminal without input", () => {
  const { showing, asked, does } = view(true);
  showing.told(selection("a", "history"));
  showing.told(show(1));
  does();
  expect(asked()).toEqual(["begin 80x24"]);
});

test("WTERM-09: with too little room nothing typed, pasted or done with the mouse is sent, and the picture stays", () => {
  const { showing, sent, asked, does } = view();
  showing.told(selection("a"));
  showing.told(show(1));
  does();
  sent();
  asked();
  showing.fits(false);
  expect(asked()).toEqual(["freeze"]);
  expect(showing.drives).toBe(false);
  showing.typed(KEYS, input);
  showing.typed(POINTER, input);
  showing.pasted("text");
  expect(sent()).toEqual([]);
  // What comes of the session is drawn, and nothing that comes thaws it.
  showing.bytes(new Uint8Array(3));
  does();
  showing.told({ ...selection("a"), control: "restoring" });
  showing.told(show(2));
  does();
  expect(asked()).toEqual(["draw 3", "begin 80x24"]);
  expect(sent()).toEqual([ack(1, 3), ack(2, 0)]);
  showing.typed(KEYS, input);
  expect(sent()).toEqual([]);
  showing.fits(true);
  expect(asked()).toEqual(["thaw"]);
  expect(showing.drives).toBe(true);
  showing.typed(KEYS, input);
  expect(sent()).toEqual([[0, 0, 0, 2, 0, 0x61]]);
});

test("WTERM-09: room alone does not have history or a stale picture take input", () => {
  const { showing, asked, does } = view();
  showing.told(selection("a", "history"));
  showing.told(show(1));
  does();
  asked();
  showing.fits(false);
  showing.fits(true);
  expect(asked()).toEqual([]);
  expect(showing.drives).toBe(false);
  const stale = view(true);
  stale.showing.fits(true);
  expect(stale.asked()).toEqual([]);
});

test("WTERM-09: a connection that begins with too little room takes no input until there is some", () => {
  const { showing, sent, asked, does } = view(false, true);
  showing.told(selection("a"));
  showing.told(show(1));
  does();
  expect(asked()).toEqual(["freeze", "begin 80x24"]);
  showing.typed(KEYS, input);
  expect(sent()).toEqual([ack(1, 0)]);
  showing.fits(true);
  expect(asked()).toEqual(["thaw"]);
  showing.typed(KEYS, input);
  expect(sent()).toEqual([[0, 0, 0, 1, 0, 0x61]]);
});

test("#2366: a picture has begun from the first show on, whether the screen has come to it or not", () => {
  const { showing, does } = view(true);
  expect(showing.began).toBe(false);
  showing.told({ type: "selection", session: "s1", view: "live", control: "controlling", message: null, older_omitted: false });
  expect(showing.began).toBe(false);
  showing.told({ type: "show", restoration: 1, session: "s1", columns: 80, rows: 24 });
  expect(showing.began).toBe(true);
  does();
  expect(showing.began).toBe(true);
});
