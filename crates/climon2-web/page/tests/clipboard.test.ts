// WCLIP-01, WCLIP-06, WCLIP-07 and WCLIP-08 of the web monitor acceptance
// documents, in the page's logic: the command Copy session clipboard on one
// connection. Each expectation is written from those rows, from resolution
// #1263 (items 14, 16, 27 and 28) and from the web view protocol's pages of
// `clipboard_pull`, `part` and `part_ack`.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { Copies, gives, writer } from "../src/clipboard";
import type { CopyPart, Result } from "../src/messages";
import { Requests } from "../src/requests";

beforeEach(() => jest.useFakeTimers());
afterEach(() => jest.useRealTimers());

/** A write of the device's clipboard that the page began, as a browser has it. */
type Begun = {
  /** What it came to, once its text was there or was not to come. */
  text: Promise<string>;
  /** The browser ends it: it took the text, or it refuses. */
  ends(refused?: boolean): void;
};

/** The command on one connection: what it sent, what the user was told, and the writes it began. */
function copies() {
  const sent: unknown[] = [];
  const said: string[] = [];
  const writes: Begun[] = [];
  const send = (message: string) => void sent.push(JSON.parse(message));
  const requests = new Requests(send);
  const copies = new Copies({ make: (type, fields) => requests.make(type, fields), send, says: (text) => void said.push(`${text}`) });
  const write = (text: Promise<string>) => {
    const { promise, resolve, reject } = Promise.withResolvers<void>();
    writes.push({ text, ends: (refused = false) => (refused ? reject(new Error("not allowed")) : resolve()) });
    return promise;
  };
  // The command as the page runs it, with the browser's write.
  const made = Object.assign(copies, { copies: (session: string) => Copies.prototype.copies.call(copies, session, write) });
  return { made, sent: () => sent.splice(0), said: () => said.splice(0), writes };
}

/** What `text` came to: its words, or why it never will be there. */
const came = (text: Promise<string>) => text.then((whole) => ({ whole }), (why: Error) => why.message);
/** Lets what was settled be heard. */
const settled = async () => {
  for (let turn = 0; turn < 5; turn += 1) {
    await Promise.resolve();
  }
};

const part = (id: number, number: number, text: string, last = false): CopyPart => ({ type: "part", id, number, text, last });
const done = (id: number): Result => ({ type: "result", id, error: null });
const failed = (id: number, code: string, text: string | null): Result => ({ type: "result", id, error: { code, text } });
const pull = (id: number, session: string) => ({ type: "clipboard_pull", id, session });
const ack = (id: number, number: number) => ({ type: "part_ack", id, number });

test("WCLIP-07: the write begins as the command runs, and ends with the whole copy once its result came", async () => {
  const { made, sent, said, writes } = copies();
  expect(writes).toEqual([]);
  made.copies("0b7c");
  // Before anything came, and before this turn is over.
  expect(writes.length).toBe(1);
  expect(sent()).toEqual([pull(1, "0b7c")]);
  let whole: string | undefined;
  void writes[0].text.then((text) => (whole = text));
  made.came(part(1, 0, "one\r\n"));
  made.came(part(1, 1, "\x1b[two\u{1F600}"));
  made.came(part(1, 2, " three", true));
  // Each part but the last is acknowledged, and nothing is used yet.
  expect(sent()).toEqual([ack(1, 0), ack(1, 1)]);
  await settled();
  expect(whole).toBeUndefined();
  // The answer to another request is not this one's.
  made.answered(done(7));
  await settled();
  expect(whole).toBeUndefined();
  made.answered(done(1));
  await settled();
  expect(whole).toBe("one\r\n\x1b[two\u{1F600} three");
  // Not said before the browser has it.
  expect(said()).toEqual([]);
  writes[0].ends();
  await settled();
  expect(said()).toEqual(["Copied to this device's clipboard"]);
  expect(sent()).toEqual([]);
});

test("WCLIP-01: every run fetches again, and nothing is fetched or written without one", async () => {
  const { made, sent, said, writes } = copies();
  // A part and an answer that nothing asked for begin nothing.
  made.came(part(1, 0, "unasked"));
  made.answered(done(1));
  made.loses();
  await settled();
  expect([sent(), said(), writes]).toEqual([[], [], []]);

  made.copies("0b7c");
  made.came(part(1, 0, "first", true));
  made.answered(done(1));
  writes[0].ends();
  await settled();
  // What came after its result is no part of anything.
  made.came(part(1, 1, "late"));
  made.answered(done(1));
  await settled();
  expect(sent()).toEqual([pull(1, "0b7c")]);
  expect(said()).toEqual(["Copied to this device's clipboard"]);

  made.copies("0b7c");
  expect(sent()).toEqual([pull(2, "0b7c")]);
  made.came(part(2, 0, "second", true));
  made.answered(done(2));
  expect(await came(writes[1].text)).toEqual({ whole: "second" });
  expect(writes.length).toBe(2);
});

test("WCLIP-06: each ending says its own words and writes nothing", async () => {
  const endings: [string, string | null, string][] = [
    ["no_copy", "This session has no copy", "This session has no copy"],
    ["ended", "The copy went with the session", "The copy went with the session"],
    ["unreachable", "Cannot reach the session", "Cannot reach the session"],
    ["not_arrived", "The copy did not arrive", "The copy did not arrive"],
    ["too_large", "Copy too large for this monitor (1024.1 KiB, limit 1024 KiB)", "Copy too large for this monitor (1024.1 KiB, limit 1024 KiB)"],
    ["not_text", "This copy is not text a browser can take", "This copy is not text a browser can take"],
    ["gone", null, "This session is no longer listed"],
    ["abandoned", null, "Another web view fetched a copy: nothing was copied here"],
    // One that says nothing of itself did not arrive.
    ["unavailable", null, "The copy did not arrive"],
  ];
  for (const [code, text, says] of endings) {
    const { made, said, writes } = copies();
    made.copies("0b7c");
    // What came of it before is no copy: it is not whole.
    made.came(part(1, 0, "some of it"));
    made.answered(failed(1, code, text));
    expect(await came(writes[0].text), code).toBe("no copy");
    // The browser's write ends with it, of which nothing more is said.
    writes[0].ends(true);
    await settled();
    expect(said(), code).toEqual([says]);
    jest.advanceTimersByTime(60_000);
    expect(said(), code).toEqual([]);
  }
});

test("WCLIP-06: after one second the page says that the copy is being fetched, once", async () => {
  const { made, said, writes } = copies();
  made.copies("0b7c");
  jest.advanceTimersByTime(999);
  expect(said()).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(said()).toEqual(["Fetching the copy…"]);
  made.came(part(1, 0, "slow", true));
  jest.advanceTimersByTime(60_000);
  expect(said()).toEqual([]);
  made.answered(done(1));
  writes[0].ends();
  await settled();
  expect(said()).toEqual(["Copied to this device's clipboard"]);

  // One that ended within the second says only how it ended.
  made.copies("0b7c");
  jest.advanceTimersByTime(999);
  made.answered(failed(2, "no_copy", "This session has no copy"));
  jest.advanceTimersByTime(60_000);
  expect(said()).toEqual(["This session has no copy"]);
  made.copies("0b7c");
  jest.advanceTimersByTime(999);
  made.answered(done(3));
  jest.advanceTimersByTime(60_000);
  writes[2].ends();
  await settled();
  expect(said()).toEqual(["Copied to this device's clipboard"]);
});

test("WCLIP-07: a write that the browser refuses is said in fixed words, and its text is dropped", async () => {
  // Refused once the copy is there.
  const late = copies();
  late.made.copies("0b7c");
  late.made.came(part(1, 0, "CLIP-SECRET", true));
  late.made.answered(done(1));
  late.writes[0].ends(true);
  await settled();
  expect(late.said()).toEqual(["The browser did not allow the copy"]);

  // Refused before it is: what comes of the copy is taken and not kept.
  const { made, sent, said, writes } = copies();
  made.copies("0b7c");
  sent();
  writes[0].ends(true);
  await settled();
  expect(said()).toEqual(["The browser did not allow the copy"]);
  made.came(part(1, 0, "CLIP-"));
  made.came(part(1, 1, "SECRET", true));
  expect(sent()).toEqual([ack(1, 0)]);
  made.answered(done(1));
  expect(await came(writes[0].text)).toBe("no copy");
  jest.advanceTimersByTime(60_000);
  expect(said()).toEqual([]);
  // Running the command again fetches again.
  made.copies("0b7c");
  expect(sent()).toEqual([pull(2, "0b7c")]);
  made.came(part(2, 0, "CLIP-SECRET", true));
  made.answered(done(2));
  expect(await came(writes[1].text)).toEqual({ whole: "CLIP-SECRET" });
  writes[1].ends();
  await settled();
  expect(said()).toEqual(["Copied to this device's clipboard"]);

  // Refused, and then the fetch fails: the refusal was said, and nothing more is.
  const both = copies();
  both.made.copies("0b7c");
  both.writes[0].ends(true);
  await settled();
  both.made.answered(failed(1, "ended", "The copy went with the session"));
  await settled();
  expect(both.said()).toEqual(["The browser did not allow the copy"]);
});

test("WCLIP-07: a browser that ends a write before the copy came wrote nothing, and the page does not say that it did", async () => {
  const { made, said, writes } = copies();
  made.copies("0b7c");
  writes[0].ends();
  await settled();
  expect(said()).toEqual([]);
  made.came(part(1, 0, "whole", true));
  made.answered(done(1));
  expect(await came(writes[0].text)).toEqual({ whole: "whole" });
  await settled();
  expect(said()).toEqual([]);
});

test("WCLIP-08: a lost connection ends the fetch, which writes nothing and says so", async () => {
  const { made, sent, said, writes } = copies();
  made.copies("0b7c");
  made.came(part(1, 0, "half"));
  sent();
  made.loses();
  expect(await came(writes[0].text)).toBe("no copy");
  writes[0].ends(true);
  await settled();
  expect(said()).toEqual(["The copy did not arrive"]);
  // Nothing of it goes on: no part is taken, no answer heard, no word said later.
  made.came(part(1, 1, "rest", true));
  made.answered(done(1));
  made.loses();
  jest.advanceTimersByTime(60_000);
  await settled();
  expect([sent(), said(), writes.length]).toEqual([[], [], 1]);

  // One whose write was refused already says nothing more.
  const refused = copies();
  refused.made.copies("0b7c");
  refused.writes[0].ends(true);
  await settled();
  refused.said();
  refused.made.loses();
  expect(refused.said()).toEqual([]);

  // A copy that came whole before the loss is still the browser's to write.
  const whole = copies();
  whole.made.copies("0b7c");
  whole.made.came(part(1, 0, "whole", true));
  whole.made.answered(done(1));
  whole.made.loses();
  expect(await came(whole.writes[0].text)).toEqual({ whole: "whole" });
  whole.writes[0].ends();
  await settled();
  expect(whole.said()).toEqual(["Copied to this device's clipboard"]);
});

test("WCLIP-04: a later run takes the place of the one before it, which writes nothing and says nothing", async () => {
  const { made, sent, said, writes } = copies();
  made.copies("0b7c");
  made.came(part(1, 0, "old "));
  made.copies("51d0");
  expect(sent()).toEqual([pull(1, "0b7c"), ack(1, 0), pull(2, "51d0")]);
  expect(await came(writes[0].text)).toBe("no copy");
  writes[0].ends(true);
  // A part of the earlier one that was on its way is not taken, and not acknowledged.
  made.came(part(1, 1, "copy"));
  made.answered(failed(1, "abandoned", null));
  jest.advanceTimersByTime(999);
  expect([sent(), said()]).toEqual([[], []]);
  // The second counts its own second.
  jest.advanceTimersByTime(1);
  expect(said()).toEqual(["Fetching the copy…"]);
  made.came(part(2, 0, "new", true));
  made.answered(done(2));
  expect(await came(writes[1].text)).toEqual({ whole: "new" });
  writes[1].ends();
  await settled();
  expect(said()).toEqual(["Copied to this device's clipboard"]);
});

/** A clipboard item as a browser makes it, which keeps what it was made of. */
class Item {
  constructor(readonly items: Record<string, Promise<Blob>>) {}
}

test("WCLIP-07: the browser is handed the text as a promise, in the turn that asks", async () => {
  const written: Item[][] = [];
  const clipboard = { write: async (items: Item[]) => void written.push(items) };
  const write = writer(clipboard as never, Item as never);
  const { promise, resolve } = Promise.withResolvers<string>();
  const wrote = write?.(promise);
  expect(written.length).toBe(1);
  expect(written[0].length).toBe(1);
  expect(Object.keys(written[0][0].items)).toEqual(["text/plain"]);
  resolve("one\r\ntwo\u{1F600}");
  const blob = await written[0][0].items["text/plain"];
  expect(blob.type).toStartWith("text/plain");
  expect(await blob.text()).toBe("one\r\ntwo\u{1F600}");
  expect(await wrote).toBeUndefined();
});

test("WCLIP-07: a browser that cannot take the write refuses it, and one with no clipboard function has no write", async () => {
  const throws = {
    write() {
      throw new Error("not allowed");
    },
  };
  const { promise } = Promise.withResolvers<string>();
  const refused = writer(throws as never, Item as never)?.(promise);
  expect(await refused?.then(() => "written", () => "refused")).toBe("refused");
  const clipboard = { write: async () => {} };
  expect(writer(clipboard as never, Item as never)).toBeDefined();
  expect(writer(undefined, Item as never)).toBeUndefined();
  expect(writer({} as never, Item as never)).toBeUndefined();
  expect(writer({ write: "write" } as never, Item as never)).toBeUndefined();
  expect(writer(clipboard as never, undefined)).toBeUndefined();
  expect(writer(clipboard as never, {} as never)).toBeUndefined();
});

test("WTERM-10: Copy selection writes the user's text in their turn and says how many characters it is", async () => {
  const said: string[] = [];
  const says = (text: string) => void said.push(text);
  const { promise, resolve } = Promise.withResolvers<void>();
  const wrote: Promise<string>[] = [];
  const ended = gives("two\nrows", (text) => (wrote.push(text), promise), says);
  // Before this turn is over.
  expect(wrote.length).toBe(1);
  expect(await wrote[0]).toBe("two\nrows");
  await settled();
  expect(said).toEqual([]);
  resolve();
  expect(await ended).toBe(true);
  expect(said.splice(0)).toEqual(["Copied 8 characters"]);
  expect(await gives("text", () => Promise.reject(new Error("not allowed")), says)).toBe(false);
  expect(said.splice(0)).toEqual(["The browser did not allow the copy"]);
  // Nothing to copy, and nothing to copy it with.
  const never = () => {
    throw new Error("nothing is to be written");
  };
  expect(await gives("", never, says)).toBe(false);
  expect(await gives("text", undefined, says)).toBe(false);
  expect(said).toEqual([]);
});
