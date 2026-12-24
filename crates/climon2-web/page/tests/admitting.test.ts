// WSIGN-04 and WSIGN-08 of the web monitor acceptance documents, in the
// page's logic: what the dialog of a pairing that this browser started
// shows, from the code to the check number, and which press of Approve
// counts. Each expectation is written from those rows, from resolution
// #236, items 5 and 7, resolution #1139, item 9, and from the web view
// protocol's pages for `pairing` and `pairing_approve`.
import { expect, test } from "bun:test";
import { Admitting, grouped, left } from "../src/admitting";
import type { Invited } from "../src/messages";

const ADDRESS = "http://localhost:7280";
const CODE: Invited = { state: "code", address: ADDRESS, code: "7KQ2MZ4T", expires_ms: 120_000 };
const CHECK: Invited = {
  state: "check",
  address: "https://buildbox.example.net",
  check_number: "249807",
  suggested_name: "Safari, iPhone",
};

/** A dialog's state on a clock that the test moves. */
function admitting() {
  const clock = { now: 1_000 };
  return { clock, admitting: new Admitting(() => clock.now) };
}

test("a code is shown as two groups of four, and a check number as two of three", () => {
  expect(grouped("7KQ2MZ4T", 4)).toBe("7KQ2 MZ4T");
  expect(grouped("249807", 3)).toBe("249 807");
  expect(grouped("041977", 3)).toBe("041 977");
  expect(grouped("ABCDE", 2)).toBe("AB CD E");
  expect(grouped("", 3)).toBe("");
});

test("the time a code has left is said in minutes and seconds, a part of a second as a whole one", () => {
  expect(left(120_000)).toBe("It works for 2:00 more.");
  expect(left(119_999)).toBe("It works for 2:00 more.");
  expect(left(119_000)).toBe("It works for 1:59 more.");
  expect(left(60_000)).toBe("It works for 1:00 more.");
  expect(left(59_001)).toBe("It works for 1:00 more.");
  expect(left(9_000)).toBe("It works for 0:09 more.");
  expect(left(1)).toBe("It works for 0:01 more.");
  expect(left(0)).toBe("This code no longer works.");
  expect(left(-5_000)).toBe("This code no longer works.");
});

test("with no pairing under way nothing is shown, and Approve does nothing", () => {
  const { admitting: none } = admitting();
  expect(none.shown).toBeUndefined();
  expect(none.said).toBe("");
  expect(none.approves()).toBe(false);
  none.pressed();
  expect(none.approves()).toBe(false);
});

test("WSIGN-04: a pairing that waits for its code shows the code, its address and the time it has left", () => {
  const { admitting: dialog, clock } = admitting();
  dialog.tells(CODE);
  expect(dialog.shown).toEqual({
    at: "code",
    address: ADDRESS,
    code: "7KQ2 MZ4T",
    left: "It works for 2:00 more.",
  });
  expect(dialog.said).toBe("Waiting for a browser to enter the code.");
  // The page counts the time down itself, on its own clock.
  clock.now += 61_000;
  expect(dialog.shown).toMatchObject({ left: "It works for 0:59 more." });
  clock.now += 59_000;
  expect(dialog.shown).toMatchObject({ left: "This code no longer works." });
  // A press of Approve counts for nothing while no browser waits.
  dialog.pressed();
  expect(dialog.approves()).toBe(false);
});

test("WSIGN-08: a web view that connects later is told the time the code has left then", () => {
  const { admitting: dialog, clock } = admitting();
  clock.now = 500_000;
  dialog.tells({ ...CODE, expires_ms: 45_500 });
  expect(dialog.shown).toMatchObject({ left: "It works for 0:46 more." });
  clock.now += 500;
  expect(dialog.shown).toMatchObject({ left: "It works for 0:45 more." });
  // What is told next takes its place.
  dialog.tells({ ...CODE, code: "ABCDEFGH", expires_ms: 120_000 });
  expect(dialog.shown).toMatchObject({ code: "ABCD EFGH", left: "It works for 2:00 more." });
});

test("WSIGN-04: once a browser entered the code the dialog shows its check number, the address it used and its name", () => {
  const { admitting: dialog } = admitting();
  dialog.tells(CODE);
  dialog.tells(CHECK);
  expect(dialog.shown).toEqual({
    at: "check",
    address: "https://buildbox.example.net",
    number: "249 807",
    suggested: "Safari, iPhone",
  });
  expect(dialog.said).toBe(
    "A browser entered the code at https://buildbox.example.net. Its check number is 249 807.",
  );
  // The name that a browser gave itself is cleaned as every name is.
  dialog.tells({ ...CHECK, suggested_name: ` a\u001b[2Jb${"x".repeat(100)}` });
  expect(dialog.shown).toMatchObject({ suggested: `a[2Jb${"x".repeat(59)}` });
  dialog.tells(null);
  expect(dialog.shown).toBeUndefined();
  expect(dialog.said).toBe("");
});

test("WSIGN-04: Approve counts only for a press that began after the check number was shown", () => {
  const { admitting: dialog } = admitting();
  dialog.tells(CODE);
  // A press that began while the code was shown, and ends on Approve.
  dialog.pressed();
  dialog.tells(CHECK);
  expect(dialog.approves()).toBe(false);
  // The next press is of what is shown now.
  dialog.pressed();
  expect(dialog.approves()).toBe(true);
  // The same browser told again changes nothing of that.
  dialog.tells({ ...CHECK });
  expect(dialog.approves()).toBe(true);
});

test("WSIGN-04: a press does not carry over to another browser, another pairing or the end of one", () => {
  const { admitting: dialog } = admitting();
  dialog.tells(CHECK);
  dialog.pressed();
  expect(dialog.approves()).toBe(true);
  // Another browser's check number took its place under the press.
  dialog.tells({ ...CHECK, check_number: "041977" });
  expect(dialog.approves()).toBe(false);
  dialog.pressed();
  expect(dialog.approves()).toBe(true);
  // A new pairing, and the browser that enters its code.
  dialog.tells(CODE);
  expect(dialog.approves()).toBe(false);
  dialog.tells({ ...CHECK, check_number: "041977" });
  expect(dialog.approves()).toBe(false);
  dialog.pressed();
  expect(dialog.approves()).toBe(true);
  dialog.tells(null);
  expect(dialog.approves()).toBe(false);
  dialog.tells(CHECK);
  expect(dialog.approves()).toBe(false);
});
