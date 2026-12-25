// WSEL-11 of the web monitor acceptance documents in the page's logic: what
// the confirmation of a Delete shows, what it asks the web monitor for, and
// what the user is told when that was refused. Each expectation is written
// from that row, resolution #1137 and the web view protocol's page for
// `session_delete`.
import { expect, test } from "bun:test";
import { Deletion, aimed, deletes } from "../src/delete";
import type { Result, Row } from "../src/messages";
import { row } from "./row";

const REMOVE = { delete: "remove", delete_label: "Remove" } as const;
const PENDING = { delete: "pending", delete_label: null } as const;

/** A confirmation that is not open, and what it asked for: each session with the offer. */
function made() {
  const asked: string[] = [];
  const deletion = new Deletion((session, offer) => asked.push(`${session} ${offer}`));
  return { asked, deletion };
}

/** The answer to the request `id`, refused with `code` if one is given. */
function result(id: number, code?: string): Result {
  return { type: "result", id, error: code === undefined ? null : { code, text: null } };
}

test("it opens for a listed session, and not for one that is being deleted", () => {
  const { deletion } = made();
  expect(deletion.opens(row("1"))).toBe(true);
  expect(deletion.opens(row("2", PENDING))).toBe(false);
  expect(deletion.opens(undefined)).toBe(false);
  // What was refused to open took nothing's place.
  expect(deletion.asks([row("1"), row("2", PENDING)])?.label).toBe("bash");
});

test("it names the session and what will happen, in the web monitor's words", () => {
  const { deletion } = made();
  const api = row("1", { name: "api", title: "vim", state: "running", status: "Running", machine: "laptop" });
  deletion.opens(api);
  expect(deletion.asks([row("2"), api])).toEqual({
    label: "api • vim",
    machine: "laptop",
    state: "running",
    status: "Running",
    does: "Terminate and remove",
  });
});

test("it keeps to its session and to what it offered, and says how the session stands now", () => {
  const { asked, deletion } = made();
  deletion.opens(row("1", { title: "build", status: "Running" }));
  const ended = row("1", { title: "build", state: "succeeded", status: "Succeeded", ...REMOVE });
  // Its place in the list changed too.
  const rows = [row("2", { title: "other" }), ended];
  expect(deletion.asks(rows)).toMatchObject({ label: "build", status: "Succeeded", does: "Terminate and remove" });
  deletion.confirms();
  expect(asked).toEqual(["1 terminate"]);
});

test("it is over once its session is gone, or is being deleted from elsewhere", () => {
  const { deletion } = made();
  expect(deletion.asks([row("1")])).toBeUndefined();
  deletion.opens(row("1"));
  expect(deletion.asks([row("2")])).toBeUndefined();
  expect(deletion.asks([row("1", PENDING)])).toBeUndefined();
});

test("it asks once for each time it was opened, and for nothing once it was closed", () => {
  const { asked, deletion } = made();
  deletion.confirms();
  deletion.opens(row("1", REMOVE));
  deletion.confirms();
  deletion.confirms();
  expect(asked).toEqual(["1 remove"]);
  deletion.opens(row("2"));
  deletion.forgets();
  expect(deletion.asks([row("2")])).toBeUndefined();
  deletion.confirms();
  expect(asked).toEqual(["1 remove"]);
});

test("the user is told why a session was not deleted, once, and of no other request", () => {
  const { deletion } = made();
  const refused = (code?: string) => {
    deletion.opens(row("1"));
    deletion.confirms();
    // Its number is how many were asked for.
    return code;
  };
  refused();
  expect(deletion.answered(result(1))).toBeUndefined();
  expect(deletion.answered(result(1, "conflict"))).toBeUndefined();
  refused();
  refused();
  expect(deletion.answered(result(7, "conflict"))).toBeUndefined();
  expect(deletion.answered(result(3, "conflict"))).toBe("Not deleted: the session has changed");
  expect(deletion.answered(result(2, "gone"))).toBe("Not deleted: the session is gone already");
  refused();
  expect(deletion.answered(result(4, "unavailable"))).toBe("The session was not deleted");
});

test("#2211: a session that the user deleted is told of once, when the rows have it no more", () => {
  const { deletion } = made();
  const confirmed = (session: string) => {
    deletion.opens(row(session));
    deletion.confirms();
  };
  const done = (...left: string[]) => [...deletion.done(left.map((session) => row(session)))];
  expect(done()).toEqual([]);
  confirmed("1");
  confirmed("2");
  confirmed("3");
  // It is listed for as long as it is not known to be gone, whatever was answered.
  deletion.answered(result(1));
  expect(done("1", "2", "3")).toEqual([]);
  expect(done("2", "3")).toEqual(["1"]);
  expect(done("2", "3")).toEqual([]);
  // One that was refused is not deleted by this user, however it goes.
  deletion.answered(result(2, "conflict"));
  expect(done("3")).toEqual([]);
  // One that was only asked about is not either.
  deletion.opens(row("4"));
  expect(done("3", "4")).toEqual([]);
  // The next connection may be the first to say that it is gone, once it has told any session.
  deletion.renews();
  expect([...deletion.done(undefined)]).toEqual([]);
  expect(done()).toEqual(["3"]);
});

test("Left and Right go to Cancel and to the other button", () => {
  const key = { keyCode: 0, isComposing: false, ctrlKey: false, altKey: false, metaKey: false, shiftKey: false };
  expect(aimed({ ...key, key: "ArrowRight" }, "rebind")).toBe("rebind-confirm");
  expect(aimed({ ...key, key: "ArrowLeft" })).toBe("delete-cancel");
  expect(aimed({ ...key, key: "ArrowRight" })).toBe("delete-confirm");
  expect(aimed({ ...key, key: "ArrowUp" })).toBeUndefined();
  for (const held of ["ctrlKey", "altKey", "metaKey", "shiftKey"]) {
    expect(aimed({ ...key, key: "ArrowRight", [held]: true })).toBeUndefined();
    expect(deletes({ ...key, key: "Delete", [held]: true })).toBe(false);
  }
});

test("Delete alone asks for the confirmation, and not one that an input method took", () => {
  const key = { keyCode: 46, isComposing: false, ctrlKey: false, altKey: false, metaKey: false, shiftKey: false };
  expect(deletes({ ...key, key: "Delete" })).toBe(true);
  expect(deletes({ ...key, key: "Backspace" })).toBe(false);
  expect(deletes({ ...key, key: "Delete", isComposing: true })).toBe(false);
  expect(deletes({ ...key, key: "Delete", keyCode: 229 })).toBe(false);
});

test("Delete in the search field edits the search while there is something at its cursor to take", () => {
  const key = { key: "Delete", keyCode: 46, isComposing: false, ctrlKey: false, altKey: false, metaKey: false, shiftKey: false };
  const field = (value: string, selectionStart: number | null) => ({ value, selectionStart });
  // At the start, in the middle, and with all of it selected.
  expect(deletes(key, field("build", 0))).toBe(false);
  expect(deletes(key, field("build", 4))).toBe(false);
  // Nothing follows the cursor.
  expect(deletes(key, field("build", 5))).toBe(true);
  expect(deletes(key, field("", 0))).toBe(true);
});

test("a row's Delete is one of the web monitor's three words", () => {
  const offers: Row["delete"][] = ["terminate", "remove", "pending"];
  const { deletion } = made();
  expect(offers.map((offer) => deletion.opens(row("1", { delete: offer })))).toEqual([true, true, false]);
});

test("a Delete that a lost connection did not answer is no request of the next one", () => {
  const { deletion } = made();
  deletion.opens(row("1"));
  deletion.confirms();
  deletion.renews();
  expect(deletion.answered(result(1, "conflict"))).toBeUndefined();
  // A confirmation that is open stays, for its user to confirm.
  deletion.opens(row("2"));
  deletion.renews();
  expect(deletion.asks([row("2")])).toBeDefined();
});
