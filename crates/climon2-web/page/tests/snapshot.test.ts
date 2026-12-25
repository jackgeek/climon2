// WTERM-08 and WMSG-05 of the web monitor acceptance documents, in the
// page's logic: the snapshots of one connection. Each expectation is written
// from the web view protocol's Parts and its page of `snapshot_take`.
import { expect, test } from "bun:test";
import type { Copied, Part, Result } from "../src/messages";
import { Requests } from "../src/requests";
import { Snapshots, type Taken } from "../src/snapshot";

/** The snapshots of a connection, what was sent on it and what they came to. */
function snapshots() {
  const sent: unknown[] = [];
  const came: Taken[] = [];
  const send = (message: string) => void sent.push(JSON.parse(message));
  const requests = new Requests(send);
  const made = new Snapshots((type, fields) => requests.make(type, fields), send, (taken) => came.push(taken));
  return { made, sent: () => sent.splice(0), came: () => came.splice(0) };
}

const row = (text: string) => ({ text, wrapped: false });
const part = (id: number, number: number, last: boolean): Part => ({
  type: "part",
  id,
  number,
  rows: [row(`${id}.${number}`), row("")],
  last,
});
const done = (id: number, older_omitted = false): Copied => ({ type: "result", id, error: null, older_omitted });
const take = (id: number, session: string) => ({ type: "snapshot_take", id, session });
const ack = (id: number, number: number) => ({ type: "part_ack", id, number });

test("WTERM-08: a snapshot is its parts, once its result came, and says whether it is cut", () => {
  for (const older of [true, false]) {
    const { made, sent, came } = snapshots();
    made.takes("a");
    expect(sent()).toEqual([take(1, "a")]);
    made.came(part(1, 0, false));
    made.came(part(1, 1, false));
    made.came(part(1, 2, true));
    expect(sent()).toEqual([ack(1, 0), ack(1, 1)]);
    made.answered({ type: "result", id: 7, error: null });
    expect(came()).toEqual([]);
    made.answered(done(1, older));
    expect(came()).toEqual([{ rows: [row("1.0"), row(""), row("1.1"), row(""), row("1.2"), row("")], older }]);
    made.answered(done(1));
    expect(came()).toEqual([]);
    made.takes("a");
    expect(sent()).toEqual([take(2, "a")]);
    made.answered(done(2));
    expect(came()).toEqual([{ rows: [], older: false }]);
  }
});

test("WTERM-08: of one that is refused or breaks off there is the reason and no text", () => {
  const { made, came } = snapshots();
  made.takes("a");
  made.came(part(1, 0, false));
  made.answered({ type: "result", id: 1, error: { code: "unavailable", text: null } });
  expect(came()).toEqual([{ refused: "unavailable" }]);
});

test("WTERM-08: one that nobody wants comes to its end unused, and the next is asked for after it", () => {
  const { made, sent, came } = snapshots();
  made.drops();
  expect(sent()).toEqual([]);
  made.takes("a");
  made.came(part(1, 0, false));
  made.drops();
  made.came(part(1, 1, false));
  expect(sent()).toEqual([take(1, "a"), ack(1, 0), ack(1, 1)]);
  made.answered(done(1));
  expect([came(), sent()]).toEqual([[], []]);

  made.takes("a");
  made.takes("b");
  made.takes("c");
  made.came(part(2, 0, true));
  expect(sent()).toEqual([take(2, "a")]);
  made.answered(done(2));
  expect([came(), sent()]).toEqual([[], [take(3, "c")]]);
  made.came(part(3, 0, true));
  made.answered(done(3));
  expect(came()).toEqual([{ rows: [row("3.0"), row("")], older: false }]);

  // Dropped once more, the one that waited is not asked for.
  made.takes("a");
  made.takes("b");
  made.drops();
  made.answered(done(4));
  expect([came(), sent()]).toEqual([[], [take(4, "a")]]);
});

test("WMSG-05: nothing of a snapshot is left once its connection is lost", () => {
  const { made, sent, came } = snapshots();
  made.takes("a");
  made.takes("b");
  made.came(part(1, 0, true));
  made.loses();
  made.came(part(1, 1, true));
  made.answered(done(1));
  expect([came(), sent()]).toEqual([[], [take(1, "a")]]);
});
