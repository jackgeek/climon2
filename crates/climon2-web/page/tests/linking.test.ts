// WLINK-03 and WLINK-04 of the web monitor acceptance documents in the page's
// logic: which form the links dialog has open, what it asks the web monitor
// for, and what the user is told of the answer. Each expectation is written
// from those rows, from resolution #1135 ("The links dialog", "Pairing runs")
// and from links-dialog.md of the terminal monitor, whose forms these are.
import { expect, test } from "bun:test";
import { FORGOTTEN, Linking, type Listed, NOT_A_PIN, NO_ADDRESS, TOO_LONG, UNHEARD } from "../src/linking";
import type { RelayCommand, Result } from "../src/messages";

const [YAK, DESK, OLD] = ["aa".repeat(32), "bb".repeat(32), "cc".repeat(32)];

function relay(relay: string, name: string, commands: RelayCommand[] = ["pair", "edit", "disconnect", "forget"]): Listed {
  return { relay, name, address: `${name}.lan:7222`, commands };
}

/** Three relays, of which the last forgot this monitor and the second is disconnected. */
const RELAYS = [relay(YAK, "yak"), relay(DESK, "desk", ["pair", "edit", "reconnect", "forget"]), relay(OLD, "old", ["pair_again", "edit", "forget"])];

/** A dialog that is open on `relays`, and what it asked for: each request by its number, from 1. */
function made(relays = RELAYS, connected = () => true) {
  const asked: [string, Record<string, string | null>][] = [];
  const linking = new Linking((type, fields) => (connected() ? asked.push([type, fields]) : undefined), []);
  linking.told(relays);
  linking.opens();
  return { asked, linking };
}

const done = (id: number): Result => ({ type: "result", id, error: null });
const refused = (id: number, code: string, text: string | null): Result => ({ type: "result", id, error: { code, text } });
const paired = (id: number, known: boolean, relay = DESK) =>
  ({ ...done(id), relay, name: "desk", suggested: "buildbox", fingerprint: "1a2b-3c4d", known }) as Result;

test("it opens on the first relay, or on the one that a toast named, with no form", () => {
  const { linking } = made();
  expect([linking.highlighted, linking.form, linking.said, linking.error]).toEqual([YAK, undefined, undefined, undefined]);
  linking.opens("desk");
  expect(linking.highlighted).toBe(DESK);
  expect(linking.relay?.name).toBe("desk");
  // A name that no relay has leaves the highlight where it was.
  linking.opens("gone");
  expect(linking.highlighted).toBe(DESK);
  linking.runs("pair");
  linking.said = "before";
  linking.error = "before";
  linking.opens();
  expect([linking.form, linking.said, linking.error]).toEqual([undefined, undefined, undefined]);
  // With no relay there is no highlight.
  expect(made([]).linking.highlighted).toBe(null);
  expect(made([]).linking.relay).toBe(undefined);
});

test("the highlight moves by the keys and by a press, stops at either end, and goes on to the first relay when its own is gone", () => {
  const { linking } = made();
  linking.steps(1);
  expect(linking.highlighted).toBe(DESK);
  linking.steps(5);
  expect(linking.highlighted).toBe(OLD);
  linking.steps(-1);
  expect(linking.highlighted).toBe(DESK);
  linking.steps(-7);
  expect(linking.highlighted).toBe(YAK);
  linking.highlights(OLD);
  expect(linking.highlighted).toBe(OLD);
  linking.highlights("dd");
  expect(linking.highlighted).toBe(OLD);
  linking.told(RELAYS.slice(0, 2));
  expect(linking.highlighted).toBe(YAK);
  linking.told([]);
  expect(linking.highlighted).toBe(null);
  linking.steps(1);
  expect(linking.highlighted).toBe(null);
});

test("wlink_03: a pairing with a new relay asks once for the address and the digits of the PIN, and keeps no PIN", () => {
  const { asked, linking } = made();
  linking.highlights(OLD);
  linking.runs("pair");
  expect(linking.form).toEqual({ kind: "pair", relay: null, address: "" });
  expect(linking.submits("  ", "1234-5678")).toBe(false);
  expect(linking.error).toBe(NO_ADDRESS);
  for (const pin of ["", "1234567", "123456789", "1234567a", "1234_5678", "１２３４５６７８"]) {
    expect(linking.submits("yak.lan:7222", pin), pin).toBe(false);
    expect(linking.error).toBe(NOT_A_PIN);
  }
  expect(linking.submits("x".repeat(256), "12345678")).toBe(false);
  expect(linking.error).toBe(TOO_LONG);
  expect(asked).toEqual([]);
  expect(linking.pairs).toBe(false);
  expect(linking.submits(" new.lan:7222 ", "12 34-56 78")).toBe(true);
  expect(asked).toEqual([["relay_pair", { relay: null, address: "new.lan:7222", pin: "12345678" }]]);
  expect([linking.pairs, linking.error]).toEqual([true, undefined]);
  expect(linking.form).toEqual({ kind: "pair", relay: null, address: "new.lan:7222" });
  // Nothing of the dialog holds the PIN.
  expect(JSON.stringify(linking)).not.toContain("12345678");
  // While it runs, another is not asked for.
  expect(linking.submits("other.lan:7222", "12345678")).toBe(false);
  expect(asked.length).toBe(1);
  // An address of 255 bytes is asked for.
  const { asked: long, linking: other } = made();
  other.runs("pair");
  expect(other.submits("x".repeat(255), "12345678")).toBe(true);
  expect(long.length).toBe(1);
});

test("wlink_03: a pairing with a relay that forgot this monitor names the relay, and asks only for the PIN", () => {
  const { asked, linking } = made();
  linking.highlights(OLD);
  linking.runs("pair_again");
  expect(linking.form).toEqual({ kind: "pair", relay: OLD, address: "old.lan:7222" });
  expect(linking.submits("", "nope")).toBe(false);
  expect(linking.error).toBe(NOT_A_PIN);
  expect(linking.submits("ignored.lan:1", "87654321")).toBe(true);
  expect(asked).toEqual([["relay_pair", { relay: OLD, address: null, pin: "87654321" }]]);
  expect(linking.form).toEqual({ kind: "pair", relay: OLD, address: "old.lan:7222" });
  // Its key pairs again where that applies, and with a new relay where it does not.
  const { linking: keyed } = made();
  keyed.highlights(OLD);
  keyed.keyed("pair");
  expect(keyed.form).toEqual({ kind: "pair", relay: OLD, address: "old.lan:7222" });
  keyed.cancels();
  keyed.highlights(YAK);
  keyed.keyed("pair");
  expect(keyed.form).toEqual({ kind: "pair", relay: null, address: "" });
  keyed.cancels();
  keyed.keyed("edit");
  expect(keyed.form?.kind).toBe("edit");
  // Only the key of Pair pairs again.
  keyed.cancels();
  keyed.highlights(OLD);
  keyed.keyed("edit");
  expect(keyed.form?.kind).toBe("edit");
  const { linking: none } = made([]);
  none.keyed("pair");
  expect(none.form).toEqual({ kind: "pair", relay: null, address: "" });
});

test("wlink_03: a new relay is named next, and one that was known says so under the list", () => {
  const { asked, linking } = made();
  linking.runs("pair");
  linking.submits("desk.lan:7222", "12345678");
  expect(linking.answered(paired(1, false))).toBe(true);
  expect(linking.pairs).toBe(false);
  expect(linking.highlighted).toBe(DESK);
  expect(linking.form).toEqual({ kind: "naming", relay: DESK, name: "desk", suggested: "buildbox", fingerprint: "1a2b-3c4d" });
  // The name it is remembered by asks for nothing.
  linking.saves(" desk ", "");
  expect([linking.form, asked.length]).toEqual([undefined, 1]);

  linking.runs("pair");
  linking.submits("desk.lan:7222", "12345678");
  linking.answered(paired(2, false));
  linking.saves(" buildbox ", "ignored");
  expect(asked[2]).toEqual(["relay_edit", { relay: DESK, name: "buildbox", address: null }]);
  expect(linking.form?.kind).toBe("naming");
  // A taken name is asked for again.
  expect(linking.answered(refused(3, "invalid", "a relay is called buildbox already"))).toBe(true);
  expect([linking.form?.kind, linking.error]).toEqual(["naming", "a relay is called buildbox already"]);
  linking.saves("box", "");
  expect(linking.error).toBe(undefined);
  linking.answered(done(4));
  expect([linking.form, linking.error, linking.said]).toEqual([undefined, undefined, undefined]);

  linking.highlights(OLD);
  linking.runs("pair_again");
  linking.error = "before";
  linking.submits("", "12345678");
  // The name and the fingerprint lose what changes the direction of writing in the sentence that says them.
  linking.answered({ ...paired(5, true, OLD), name: "de\u202esk", fingerprint: "1a2b\u2067-3c4d\u200f" } as Result);
  expect([linking.form, linking.error, linking.highlighted]).toEqual([undefined, undefined, OLD]);
  expect(linking.said).toBe("paired with desk (key fingerprint 1a2b-3c4d)");
});

test("wlink_03: a refused pairing leaves its form as it is and says why, a second one while one runs too", () => {
  const { asked, linking } = made();
  linking.runs("pair");
  linking.submits("desk.lan:7222", "12345678");
  linking.answered(refused(1, "busy", "a pairing is already under way"));
  expect(linking.form).toEqual({ kind: "pair", relay: null, address: "desk.lan:7222" });
  expect([linking.error, linking.said, linking.pairs]).toEqual(["a pairing is already under way", undefined, false]);
  // It can be submitted again, and each code has words where the web monitor gave none.
  expect(linking.submits("desk.lan:7222", "12345678")).toBe(true);
  expect(linking.error).toBe(undefined);
  linking.answered(refused(2, "busy", null));
  expect(linking.error).toBe("a pairing is already under way");
  linking.submits("desk.lan:7222", "12345678");
  linking.answered(refused(3, "gone", null));
  expect(linking.error).toBe(FORGOTTEN);
  linking.submits("desk.lan:7222", "12345678");
  linking.answered(refused(4, "unavailable", null));
  expect(linking.error).toBe("The web monitor could not do that");
  expect(asked.length).toBe(4);
});

test("wlink_03: a pairing whose form was closed goes on, and its end is told under the list", () => {
  const { linking } = made();
  linking.runs("pair");
  linking.submits("desk.lan:7222", "12345678");
  linking.cancels();
  expect([linking.form, linking.pairs]).toEqual([undefined, true]);
  // Another form does not hear of it.
  linking.runs("edit");
  linking.answered(refused(1, "unavailable", "cannot reach the relay"));
  expect([linking.form?.kind, linking.error, linking.said]).toEqual(["edit", undefined, "cannot reach the relay"]);
  linking.cancels();
  linking.runs("pair");
  linking.submits("desk.lan:7222", "12345678");
  linking.cancels();
  linking.runs("edit");
  linking.answered(paired(2, false));
  // The open form stays, and the new relay is highlighted.
  expect([linking.form?.kind, linking.highlighted]).toEqual(["edit", DESK]);
  linking.cancels();
  linking.runs("pair");
  linking.submits("desk.lan:7222", "12345678");
  linking.cancels();
  linking.answered(paired(3, false));
  expect(linking.form?.kind).toBe("naming");
  linking.cancels();
  linking.runs("pair");
  linking.submits("desk.lan:7222", "12345678");
  linking.cancels();
  linking.runs("edit");
  linking.answered(paired(4, true));
  expect([linking.form?.kind, linking.said]).toEqual(["edit", "paired with desk (key fingerprint 1a2b-3c4d)"]);
});

test("wlink_03: once the connection is lost, a pairing that runs is not heard of, and nothing is asked", () => {
  let connected = true;
  const { asked, linking } = made(RELAYS, () => connected);
  linking.runs("pair");
  linking.submits("desk.lan:7222", "12345678");
  linking.lost();
  expect([linking.pairs, linking.error, linking.said]).toEqual([false, UNHEARD, undefined]);
  // The answer of the connection before is no answer to anything.
  expect(linking.answered(paired(1, false))).toBe(false);
  expect(linking.form?.kind).toBe("pair");
  connected = false;
  expect(linking.submits("desk.lan:7222", "12345678")).toBe(false);
  expect([linking.pairs, asked.length]).toEqual([false, 1]);
  linking.cancels();
  linking.runs("disconnect");
  linking.runs("forget");
  linking.forgets();
  linking.runs("edit");
  linking.saves("other", "yak.lan:7222");
  expect(asked.length).toBe(1);
  expect(linking.form?.kind).toBe("edit");
  // Lost with no pairing, nothing is said; lost with its form closed, it is said under the list.
  const { linking: idle } = made();
  idle.lost();
  expect([idle.error, idle.said]).toEqual([undefined, undefined]);
  const { linking: closed } = made();
  closed.runs("pair");
  closed.submits("desk.lan:7222", "12345678");
  closed.cancels();
  closed.runs("disconnect");
  closed.lost();
  expect([closed.error, closed.said]).toEqual([undefined, UNHEARD]);
  expect(closed.answered(refused(2, "gone", null))).toBe(false);
  expect(closed.said).toBe(UNHEARD);
  // Another form that is open by then is not where a pairing's end is said.
  const { linking: other } = made();
  other.runs("pair");
  other.submits("desk.lan:7222", "12345678");
  other.cancels();
  other.runs("edit");
  other.lost();
  expect([other.form?.kind, other.error, other.said]).toEqual(["edit", undefined, UNHEARD]);
});

test("wlink_03: only the pairing form submits a pairing, and the texts are the terminal monitor's", () => {
  const { asked, linking } = made();
  expect(linking.submits("desk.lan:7222", "12345678")).toBe(false);
  linking.runs("edit");
  expect(linking.submits("desk.lan:7222", "12345678")).toBe(false);
  expect(asked).toEqual([]);
  expect([NO_ADDRESS, NOT_A_PIN]).toEqual(["type the address that reaches the relay", "a PIN is 8 digits; hyphens and spaces are ignored"]);
  expect(FORGOTTEN).toBe("this relay is no longer remembered");
  expect(TOO_LONG).toBe("that is too long: at most 255 bytes");
  expect(UNHEARD).toBe("The connection was lost. If the pairing succeeds, the relay appears in the list.");
});

test("wlink_04: a refusal says the web monitor's words, or else those of its code", () => {
  const { linking } = made();
  linking.runs("disconnect");
  linking.runs("disconnect");
  linking.runs("disconnect");
  linking.runs("disconnect");
  expect(linking.answered(refused(1, "unavailable", "the store is busy"))).toBe(true);
  expect(linking.said).toBe("the store is busy");
  linking.answered(refused(2, "busy", null));
  expect(linking.said).toBe("a pairing is already under way");
  linking.answered(refused(3, "gone", null));
  expect(linking.said).toBe("this relay is no longer remembered");
  linking.answered(refused(4, "unavailable", null));
  expect(linking.said).toBe("The web monitor could not do that");
});

test("wlink_04: Disconnect and Reconnect are asked for at once, where the web monitor says that they apply", () => {
  const { asked, linking } = made();
  linking.said = "before";
  linking.runs("reconnect");
  expect([asked, linking.said]).toEqual([[], "before"]);
  linking.runs("disconnect");
  expect(asked).toEqual([["relay_disconnect", { relay: YAK }]]);
  expect([linking.form, linking.said]).toEqual([undefined, undefined]);
  linking.highlights(DESK);
  linking.runs("disconnect");
  linking.runs("reconnect");
  expect(asked[1]).toEqual(["relay_reconnect", { relay: DESK }]);
  expect(asked.length).toBe(2);
  expect(linking.answered(refused(2, "unavailable", "pair with it again first"))).toBe(true);
  expect([linking.said, linking.error]).toEqual(["pair with it again first", undefined]);
  expect(linking.answered(done(1))).toBe(true);
  expect(linking.said).toBe("pair with it again first");
  // An answer is one's own once.
  expect(linking.answered(done(1))).toBe(false);
  expect(linking.answered(done(7))).toBe(false);
  // No command runs under a form, and none for a relay where there is none.
  linking.runs("edit");
  linking.runs("disconnect");
  linking.runs("pair");
  expect([linking.form?.kind, asked.length]).toEqual(["edit", 2]);
  const { asked: none, linking: empty } = made([]);
  empty.runs("edit");
  empty.runs("forget");
  expect([none, empty.form]).toEqual([[], undefined]);
});

test("wlink_04: an edit asks only for what changed, and for nothing where nothing did", () => {
  const { asked, linking } = made();
  linking.error = "before";
  linking.runs("edit");
  expect(linking.form).toEqual({ kind: "edit", relay: YAK, name: "yak", address: "yak.lan:7222" });
  expect(linking.error).toBeUndefined();
  linking.saves("yak", "yak.lan:7222");
  expect([linking.form, asked]).toEqual([undefined, []]);
  for (const [name, address, sent] of [
    ["ox", "yak.lan:7222", { name: "ox", address: null }],
    ["yak", "10.0.0.3:7222", { name: null, address: "10.0.0.3:7222" }],
    [" yak", "", { name: " yak", address: "" }],
  ] as const) {
    linking.runs("edit");
    linking.saves(name, address);
    expect(asked.at(-1)).toEqual(["relay_edit", { relay: YAK, ...sent }]);
    // The form waits for its answer.
    expect(linking.form?.kind).toBe("edit");
    linking.answered(done(asked.length));
    expect(linking.form).toBe(undefined);
  }
  linking.runs("edit");
  linking.saves("é".repeat(128), "yak.lan:7222");
  expect([linking.error, asked.length]).toEqual([TOO_LONG, 3]);
  linking.saves("yak", "x".repeat(256));
  expect([linking.error, asked.length]).toEqual([TOO_LONG, 3]);
  linking.saves("é".repeat(127), "x".repeat(255));
  expect(linking.error).toBeUndefined();
  expect(asked.length).toBe(4);
  linking.answered(refused(4, "invalid", "a relay is called that already"));
  expect([linking.form?.kind, linking.error, linking.said]).toEqual(["edit", "a relay is called that already", undefined]);
  // What is saved with no form open is nothing.
  linking.cancels();
  linking.saves("a", "b");
  expect(linking.submits("a", "12345678")).toBe(false);
  expect(asked.length).toBe(4);
  // The answer to an edit whose form was closed closes no other form.
  linking.runs("edit");
  linking.saves("ox", "yak.lan:7222");
  linking.cancels();
  linking.runs("edit");
  linking.answered(done(5));
  expect(linking.form?.kind).toBe("edit");
  linking.saves("ox", "yak.lan:7222");
  linking.cancels();
  linking.runs("pair");
  linking.answered(refused(6, "gone", null));
  expect([linking.form?.kind, linking.error, linking.said]).toEqual(["pair", undefined, FORGOTTEN]);
});

test("wlink_04: a Forget asks first, and is asked for once when it is confirmed", () => {
  const { asked, linking } = made();
  linking.forgets();
  linking.highlights(DESK);
  linking.runs("forget");
  expect(linking.form).toEqual({ kind: "forget", relay: DESK, name: "desk" });
  expect(asked).toEqual([]);
  linking.cancels();
  expect([linking.form, asked]).toEqual([undefined, []]);
  linking.runs("forget");
  linking.forgets();
  linking.forgets();
  expect(asked).toEqual([["relay_forget", { relay: DESK }]]);
  expect(linking.form).toBe(undefined);
  linking.told([RELAYS[0], RELAYS[2]]);
  linking.answered(done(1));
  // One's own Forget is told by the list alone.
  expect([linking.said, linking.highlighted]).toEqual([undefined, YAK]);
  // What is confirmed with another form open is nothing.
  linking.runs("edit");
  linking.forgets();
  expect([linking.form?.kind, asked.length]).toEqual(["edit", 1]);
});

test("wlink_04: a form whose relay is forgotten from elsewhere closes, and the user is told", () => {
  for (const command of ["edit", "forget", "pair_again"] as const) {
    const { linking } = made();
    linking.highlights(OLD);
    linking.runs(command);
    linking.error = "before";
    // Another relay goes: the form stays.
    linking.told([RELAYS[0], RELAYS[2]]);
    expect([linking.form?.relay, linking.said]).toEqual([OLD, undefined]);
    linking.told([RELAYS[0]]);
    expect([linking.form, linking.error, linking.said, linking.highlighted]).toEqual([undefined, undefined, FORGOTTEN, YAK]);
  }
  // A pairing with a new relay is of no relay, and stays whatever goes.
  const { linking } = made();
  linking.runs("pair");
  linking.told([]);
  expect([linking.form?.kind, linking.said]).toEqual(["pair", undefined]);
  // A Save that the web monitor refuses for the same reason says so too.
  const { linking: saved } = made();
  saved.runs("edit");
  saved.saves("ox", "yak.lan:7222");
  saved.answered(refused(1, "gone", "this relay is no longer remembered"));
  expect(saved.error).toBe(FORGOTTEN);
});
