// The passkeys in Settings (#1363): what the list says of each, and how one
// is added and removed from a web view. Each expectation is written from
// WSIGN-10 and WREV-05 of the web monitor acceptance documents, from
// resolution #236, item 10, and from the web view protocol's
// `passkey_begin`, `passkey_add` and `passkey_revoke`.
import { expect, test } from "bun:test";
import type { Result } from "../src/messages";
import { creation } from "../src/passkey";
import { type Around, Passkeys, lines, summary } from "../src/passkeys";
import { bytes, settled } from "./keys";

const GIVEN = {
  challenge: "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA",
  user: "AQIDBAUGBwgJCgsMDQ4PEA",
  exclude: ["-_8"],
};

/** What a browser returns of a new passkey, and the fields of `passkey_add` that it holds. */
const RETURNED = {
  type: "public-key",
  rawId: bytes("fbff").buffer,
  response: { clientDataJSON: bytes("7b7d").buffer, attestationObject: bytes("a0fb").buffer },
};
const FIELDS = { credential: "-_8", client_data: "e30", attestation: "oPs" };

const ADDED = "The passkey Phone was added.";
const UNABLE = "This browser could not have a passkey made here.";
const FAILED = "The web monitor could not do that.";
const FULL = "32 passkeys are kept already. Remove one before you add another.";

const done = (id: number): Result => ({ type: "result", id, error: null });
const begun = (id: number): Result => ({ ...done(id), ...GIVEN }) as Result;
const refused = (id: number, code: string, text: string | null = null): Result => ({
  type: "result",
  id,
  error: { code, text },
});

/** An error as a browser names it. */
function named(name: string): Error {
  const error = new Error(name);
  error.name = name;
  return error;
}

/** The page around the passkeys, whose device answers when the test says. */
class Fake implements Around {
  host = "localhost";
  /** Every request, in order: its number is its place, from 1. */
  readonly sent: unknown[] = [];
  readonly said: string[] = [];
  changes = 0;
  /** What the device was asked for, and what would abandon it. */
  asked: { options: PublicKeyCredentialCreationOptions; signal: AbortSignal }[] = [];
  /** Ends the device's turn: with what it returned, or with the browser's failure. */
  returns: (returned: unknown) => void = () => {};
  fails: (error: unknown) => void = () => {};

  make(type: string, fields: object): number {
    this.sent.push({ type, ...fields });
    return this.sent.length;
  }

  create(options: PublicKeyCredentialCreationOptions, signal: AbortSignal): Promise<unknown> {
    this.asked.push({ options, signal });
    return new Promise((resolve, reject) => {
      this.returns = resolve;
      this.fails = reject;
    });
  }

  say(text: string): void {
    this.said.push(text);
  }

  changed(): void {
    this.changes += 1;
  }

  /** How often the name that was typed was said to be used up. */
  used = 0;

  added(): void {
    this.used += 1;
  }
}

/** Passkeys whose user asked for one named Phone, which the web monitor let begin: the device is asked. */
function asked() {
  const page = new Fake();
  const passkeys = new Passkeys(page);
  passkeys.add("Phone");
  passkeys.answered(begun(1));
  expect(page.asked.length).toBe(1);
  return { page, passkeys };
}

test("a line says a passkey's name, cleaned, its passkey ID and the local time it was added", () => {
  const at = new Date(2030, 0, 1, 9, 5).getTime() / 1000;
  const passkeys = [
    { id: "1fe5bd18", name: " Phone\u0007's key ", added: at, last_used: null },
    { id: "5a0f34de", name: "Tablet", added: at + 86_400, last_used: null },
  ];
  expect(lines(passkeys)).toEqual([
    { id: "1fe5bd18", name: "Phone's key", added: "2030-01-01 09:05" },
    { id: "5a0f34de", name: "Tablet", added: "2030-01-02 09:05" },
  ]);
  expect(lines([])).toEqual([]);
});

test("the summary counts the passkeys, and says what one is for when there is none", () => {
  expect(summary(0)).toBe("No passkeys. A passkey lets a browser that lost its pairing pair again without a code.");
  expect(summary(1)).toBe("1 passkey");
  expect(summary(2)).toBe("2 passkeys");
});

test("wsign_10: a passkey is begun, made by the device for the web monitor's challenge, and handed over under its name", async () => {
  const page = new Fake();
  const passkeys = new Passkeys(page);
  expect(passkeys.adding).toBe(false);
  passkeys.add("  Phone\u0000 ");
  expect(page.sent).toEqual([{ type: "passkey_begin" }]);
  expect([passkeys.adding, page.changes]).toEqual([true, 1]);
  // No device is asked before the web monitor gave a challenge.
  expect(page.asked).toEqual([]);

  passkeys.answered(begun(1));
  expect(page.asked.length).toBe(1);
  expect(page.asked[0].options).toEqual(creation(GIVEN, "Phone", "localhost"));
  expect(page.asked[0].signal.aborted).toBe(false);
  expect(page.sent.length).toBe(1);

  page.returns(RETURNED);
  await settled();
  expect(page.sent[1]).toEqual({ type: "passkey_add", name: "Phone", ...FIELDS });
  expect([passkeys.adding, page.said, page.used]).toEqual([true, [], 0]);

  passkeys.answered(done(2));
  // The name was used: the page keeps it for no next passkey.
  expect([page.said, page.used]).toEqual([[ADDED], 1]);
  expect([passkeys.adding, page.changes]).toEqual([false, 2]);
  expect(page.sent.length).toBe(2);
  // Another can be added then.
  passkeys.add("Tablet");
  expect(page.sent.length).toBe(3);
});

test("one passkey is added at a time, and none without a name", () => {
  const page = new Fake();
  const passkeys = new Passkeys(page);
  passkeys.add(" \u0007 ");
  expect([page.sent, passkeys.adding, page.changes]).toEqual([[], false, 0]);
  passkeys.add("Phone");
  passkeys.add("Tablet");
  expect(page.sent).toEqual([{ type: "passkey_begin" }]);
  expect(page.changes).toBe(1);
});

test("a passkey that the web monitor does not let begin has no device asked, and the page says why", () => {
  const refusals: [Result, string][] = [
    [refused(1, "full"), FULL],
    [refused(1, "unavailable", "passkeys.json is damaged"), "passkeys.json is damaged"],
    [refused(1, "unavailable"), FAILED],
    // An answer with no error and no challenge is none to make a passkey with.
    [done(1), FAILED],
  ];
  for (const [result, says] of refusals) {
    const page = new Fake();
    const passkeys = new Passkeys(page);
    passkeys.add("Phone");
    passkeys.answered(result);
    expect([page.asked, page.said, passkeys.adding, page.changes]).toEqual([[], [says], false, 2]);
  }
});

test("a device that makes no passkey adds none, and the page says what the browser answered", async () => {
  const failures: [unknown, string][] = [
    [named("InvalidStateError"), "That device holds a passkey of this web monitor already."],
    [named("NotAllowedError"), "No passkey was added: the device made none, or the browser did not allow it."],
    [named("SecurityError"), UNABLE],
    [undefined, UNABLE],
  ];
  for (const [failure, says] of failures) {
    const { page, passkeys } = asked();
    page.fails(failure);
    await settled();
    expect([page.sent.length, page.said, passkeys.adding, page.changes]).toEqual([1, [says], false, 2]);
  }
  // What the browser returns that is no passkey is none to hand over.
  const { page, passkeys } = asked();
  page.returns({ type: "password" });
  await settled();
  expect([page.sent.length, page.said, passkeys.adding]).toEqual([1, [UNABLE], false]);
});

test("a challenge that is not as the protocol writes it has no device asked", async () => {
  const page = new Fake();
  const passkeys = new Passkeys(page);
  passkeys.add("Phone");
  passkeys.answered({ ...begun(1), challenge: "a+b" } as Result);
  await settled();
  expect([page.asked, page.said, passkeys.adding]).toEqual([[], [UNABLE], false]);
});

test("a passkey that the web monitor does not take is not said to be added", async () => {
  const kept = " If your device kept it, remove it there.";
  const refusals: [Result, string][] = [
    [refused(2, "invalid"), `The web monitor did not take that passkey.${kept}`],
    [refused(2, "full"), `${FULL}${kept}`],
    [refused(2, "unavailable", "passkeys.json is damaged"), `passkeys.json is damaged${kept}`],
    [refused(2, "unavailable"), `${FAILED}${kept}`],
  ];
  for (const [result, says] of refusals) {
    const { page, passkeys } = asked();
    page.returns(RETURNED);
    await settled();
    passkeys.answered(result);
    expect([page.said, passkeys.adding, page.changes]).toEqual([[says], false, 2]);
    // The name stays for another try.
    expect(page.used).toBe(0);
  }
});

test("only the answer to its own request moves a passkey on", async () => {
  const page = new Fake();
  const passkeys = new Passkeys(page);
  // Nothing is under way.
  passkeys.answered(begun(1));
  // In the sentence that says it was added, the name has lost what changes the direction of writing.
  passkeys.add("Pho\u202ene\u2067");
  passkeys.answered(begun(7));
  passkeys.answered(refused(0, "full"));
  expect([page.asked, page.said]).toEqual([[], []]);
  passkeys.answered(begun(1));
  // While the device is asked, no answer is waited for.
  passkeys.answered(begun(1));
  passkeys.answered(done(1));
  expect([page.asked.length, page.said, passkeys.adding]).toEqual([1, [], true]);
  page.returns(RETURNED);
  await settled();
  passkeys.answered(done(1));
  passkeys.answered(refused(3, "invalid"));
  expect([page.said, passkeys.adding]).toEqual([[], true]);
  passkeys.answered(done(2));
  expect(page.said).toEqual([ADDED]);
  // And once: it waits for no answer any more.
  passkeys.answered(done(2));
  expect(page.said).toEqual([ADDED]);
});

test("a lost connection ends what was under way, and its answers move nothing on the next one", () => {
  const page = new Fake();
  const passkeys = new Passkeys(page);
  passkeys.add("Phone");
  passkeys.remove({ id: "1fe5bd18", name: "Old" });
  passkeys.loses();
  expect([passkeys.adding, page.changes, page.said]).toEqual([false, 2, []]);
  // The numbers are those of the connection that is gone.
  passkeys.answered(begun(1));
  passkeys.answered(done(2));
  expect([page.asked, page.said]).toEqual([[], []]);
  // Told again, it is as it was.
  passkeys.loses();
  expect(page.changes).toBe(3);
});

test("a device that is asked while the connection is lost is asked no longer, and what it made all the same is not handed over", async () => {
  // The browser abandons the device, as it is told.
  const abandoned = asked();
  abandoned.passkeys.loses();
  expect(abandoned.page.asked[0].signal.aborted).toBe(true);
  abandoned.page.fails(named("AbortError"));
  await settled();
  expect([abandoned.page.sent.length, abandoned.page.said, abandoned.passkeys.adding]).toEqual([1, [], false]);

  // The device made a passkey before it was abandoned: the web monitor does not know it.
  const made = asked();
  made.passkeys.loses();
  made.page.returns(RETURNED);
  await settled();
  expect(made.page.sent.length).toBe(1);
  expect(made.page.said).toEqual([
    "A passkey was made as the connection was lost, and the web monitor does not know it. Remove it from your device.",
  ]);
  expect(made.passkeys.adding).toBe(false);

  // What is no passkey is nothing to tell of.
  const none = asked();
  none.passkeys.loses();
  none.page.returns(null);
  await settled();
  expect([none.page.sent.length, none.page.said]).toEqual([1, []]);

  // A passkey that is begun anew is not ended by the one before it.
  const again = asked();
  again.passkeys.loses();
  again.passkeys.add("Phone");
  again.page.fails(named("AbortError"));
  await settled();
  expect([again.passkeys.adding, again.page.said]).toEqual([true, []]);
});

test("a passkey is removed by its passkey ID, with nothing asked first, and the page says what came of it", () => {
  const page = new Fake();
  const passkeys = new Passkeys(page);
  const answers: [Result, string][] = [
    [done(1), "The passkey Phone's key was removed."],
    [refused(2, "gone"), "That passkey is no longer listed."],
    [refused(3, "unavailable", "passkeys.json is damaged"), "passkeys.json is damaged"],
    [refused(4, "unavailable"), FAILED],
  ];
  for (const [result, says] of answers) {
    passkeys.remove({ id: "1fe5bd18", name: "Phone's key" });
    expect(page.sent.at(-1)).toEqual({ type: "passkey_revoke", passkey: "1fe5bd18" });
    passkeys.answered(result);
    expect(page.said.at(-1)).toBe(says);
    // Once.
    passkeys.answered(result);
  }
  expect(page.said.length).toBe(4);
  // Removing is no adding, and goes on beside one.
  expect([passkeys.adding, page.changes]).toEqual([false, 0]);
  passkeys.add("Phone");
  // In the sentence a name loses what changes the direction of writing.
  passkeys.remove({ id: "5a0f34de", name: "Tab\u202elet\u2067" });
  passkeys.answered(done(6));
  expect([page.said.at(-1), passkeys.adding]).toEqual(["The passkey Tablet was removed.", true]);
});
