// The toasts of a web view, as far as the page decides them (WTOAST-01 and
// WTOAST-02 of the web monitor acceptance documents; web view protocol,
// `toast`). The page is a stand-in that has a clear spot or not, and the
// timers are Bun's fake ones, which the test moves.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import type { Toast } from "../src/messages";
import { Toasts, detailed, texts, tint, urgent } from "../src/toasts";
import { row } from "./row";

beforeEach(() => jest.useFakeTimers());
afterEach(() => jest.useRealTimers());

const toast = (id: number, rest: Partial<Toast> = {}): Toast => ({
  id,
  kind: "attention",
  session: "b/a",
  machine: null,
  state: null,
  text: `toast ${id}`,
  detail: null,
  remaining_ms: 3000,
  ...rest,
});

/** Toasts on a page that has a clear spot, can be seen and is connected, until the test says otherwise. */
function page() {
  const page = { room: true, visible: true, lost: false, holds: false };
  /** What was sent, said and asked of the page, in its order. */
  const log: string[] = [];
  let drawn: number | undefined;
  const toasts: Toasts = new Toasts(
    {
      shows({ id }) {
        drawn = page.room ? id : undefined;
        return page.room;
      },
      hides: () => void (drawn = undefined),
      says: (toast) => void log.push(`says ${toast.id}`),
      quiet: () => void log.push("quiet"),
    },
    {
      visible: () => page.visible,
      holds: () => page.holds,
      thrown() {
        if (page.lost) {
          log.push("thrown");
        }
        return page.lost;
      },
      answers: (how, id, held) => void log.push(`${how} ${id}${held ? " held" : ""}`),
      again: () => void log.push("again"),
      changed: () => void log.push(toasts.shown ? "over" : "clear"),
      goes: (session) => void log.push(`goes ${session}`),
      links: (name) => void log.push(`links ${JSON.stringify(name)}`),
    },
  );
  return { page, toasts, drawn: () => drawn, took: () => log.splice(0) };
}

test("WTERM-10: a toast waits for Snapshot mode to end, and an announcement does not", () => {
  const { page: around, toasts, drawn, took } = page();
  toasts.tells(toast(1));
  took();
  // The mode comes on over a toast that shows: the web monitor hears that there is no spot for it.
  around.holds = true;
  toasts.places();
  expect(drawn()).toBeUndefined();
  expect(took()).toEqual(["toast_blocked 1 held", "quiet", "clear"]);
  toasts.tells(null);
  toasts.places();
  expect(took()).toEqual([]);
  toasts.tells(toast(2, { kind: "announcement" }));
  expect(drawn()).toBe(2);
  expect(took()).toEqual(["says 2", "toast_shown 2", "over"]);
  toasts.tells(toast(3, { kind: "notice" }));
  expect(drawn()).toBeUndefined();
  expect(took()).toEqual(["quiet", "clear", "toast_blocked 3 held"]);
  toasts.tells(null);
  // With the mode off there is room again, and the web monitor sends what waits.
  around.holds = false;
  toasts.places();
  expect(took()).toEqual(["again"]);
});

test("WTERM-10: the web monitor hears when what a toast waits for is another thing", () => {
  const { page: around, toasts, took } = page();
  around.room = false;
  toasts.tells(toast(1));
  toasts.places();
  expect(took()).toEqual(["toast_blocked 1"]);
  around.holds = true;
  toasts.places();
  toasts.places();
  expect(took()).toEqual(["toast_blocked 1 held"]);
  around.holds = false;
  toasts.places();
  toasts.places();
  expect(took()).toEqual(["toast_blocked 1"]);
  // An announcement is not held back, though it may have no spot.
  around.holds = true;
  toasts.tells(toast(2, { kind: "announcement" }));
  expect(took()).toEqual(["toast_blocked 2"]);
});

test("WTOAST-04, TST-07: the bell rings for the toast that is on the page, and for each while toasts are held back", () => {
  const { page: around, toasts } = page();
  expect([toasts.rings(null), toasts.rings(1)]).toEqual([false, false]);
  toasts.tells(toast(1));
  expect([toasts.rings(1), toasts.rings(2), toasts.rings(null)]).toEqual([true, false, false]);
  toasts.dismissed();
  expect(toasts.rings(1)).toBe(false);
  // One with no clear spot is not on the page.
  around.room = false;
  toasts.tells(toast(2));
  expect(toasts.rings(2)).toBe(false);
  around.holds = true;
  expect([toasts.rings(2), toasts.rings(null)]).toEqual([true, true]);
});

test("wtoast_01: a toast is shown, said once and answered once, until the web monitor takes it away", () => {
  const { toasts, drawn, took } = page();
  expect(toasts.shown).toBe(false);
  toasts.tells(toast(1));
  expect(drawn()).toBe(1);
  expect(toasts.shown).toBe(true);
  expect(took()).toEqual(["says 1", "toast_shown 1", "over"]);
  toasts.places();
  expect(took()).toEqual([]);
  // Its end is the web monitor's to say.
  jest.advanceTimersByTime(60_000);
  expect(drawn()).toBe(1);
  toasts.tells(null);
  expect(drawn()).toBeUndefined();
  expect(toasts.shown).toBe(false);
  expect(took()).toEqual(["quiet", "clear"]);
  toasts.places();
  toasts.tells(null);
  expect(took()).toEqual([]);
});

test("wtoast_01: the next toast takes the place of the one before, and is said though it says the same", () => {
  const { toasts, drawn, took } = page();
  toasts.tells(toast(1, { text: "same" }));
  took();
  toasts.tells(toast(2, { text: "same" }));
  expect(drawn()).toBe(2);
  expect(took()).toEqual(["quiet", "clear", "says 2", "toast_shown 2", "over"]);
});

test("wtoast_01: a tap goes to the toast's session, and a dismissal goes nowhere", () => {
  const { toasts, drawn, took } = page();
  toasts.tells(toast(1));
  took();
  toasts.dismissed();
  expect(drawn()).toBeUndefined();
  expect(took()).toEqual(["toast_dismissed 1", "quiet", "clear"]);
  toasts.tells(toast(2));
  took();
  toasts.tapped();
  expect(took()).toEqual(["toast_dismissed 2", "quiet", "clear", "goes b/a"]);
  // A toast about no session is only dismissed.
  toasts.tells(toast(3, { session: null, kind: "overflow" }));
  took();
  toasts.tapped();
  expect(took()).toEqual(["toast_dismissed 3", "quiet", "clear"]);
  // And one that is gone hears nothing.
  toasts.tapped();
  toasts.dismissed();
  expect(took()).toEqual([]);
});

test("wlink_03: a tap on a link toast goes to its relay in the links dialog", () => {
  const { toasts, took } = page();
  toasts.tells(toast(1, { session: null, kind: "link", machine: "yak", state: "link_lost" }));
  took();
  toasts.tapped();
  expect(took()).toEqual(["toast_dismissed 1", "quiet", "clear", 'links "yak"']);
  // One that names no relay opens the dialog as it is.
  toasts.tells(toast(2, { session: null, kind: "link", machine: null }));
  took();
  toasts.tapped();
  expect(took()).toEqual(["toast_dismissed 2", "quiet", "clear", "links null"]);
  // A toast about a session goes to the session, whatever its machine.
  toasts.tells(toast(3, { machine: "yak" }));
  took();
  toasts.tapped();
  expect(took()).toEqual(["toast_dismissed 3", "quiet", "clear", "goes b/a"]);
});

test("wtoast_02: with no clear spot it waits, says so once, and shows as soon as there is one", () => {
  const { page: around, toasts, drawn, took } = page();
  around.room = false;
  toasts.tells(toast(1));
  expect(toasts.shown).toBe(false);
  expect(took()).toEqual(["toast_blocked 1"]);
  toasts.places();
  expect(took()).toEqual([]);
  around.room = true;
  toasts.places();
  expect(drawn()).toBe(1);
  expect(took()).toEqual(["says 1", "toast_shown 1", "over"]);
});

test("wtoast_02: one that loses its spot waits again, and is not said a second time", () => {
  const { page: around, toasts, drawn, took } = page();
  toasts.tells(toast(1));
  took();
  around.room = false;
  toasts.places();
  expect(drawn()).toBeUndefined();
  expect(took()).toEqual(["toast_blocked 1", "quiet", "clear"]);
  around.room = true;
  toasts.places();
  expect(took()).toEqual(["toast_shown 1", "over"]);
  // Each time it loses its spot the web monitor is told.
  around.room = false;
  toasts.places();
  expect(took()).toEqual(["toast_blocked 1", "quiet", "clear"]);
  // Taken away meanwhile, it is offered anew with another number and for its
  // whole time, and is said as a new one is.
  toasts.tells(null);
  around.room = true;
  toasts.places();
  expect(took()).toEqual(["again"]);
  toasts.tells(toast(2, { text: "toast 1" }));
  expect(took()).toEqual(["says 2", "toast_shown 2", "over"]);
});

test("wtoast_02: a page whose toast was withdrawn for want of room asks again once it has room, and once", () => {
  const { page: around, toasts, drawn, took } = page();
  around.room = false;
  toasts.tells(toast(1));
  toasts.tells(null);
  toasts.tells(null);
  toasts.places();
  expect(took()).toEqual(["toast_blocked 1"]);
  around.room = true;
  toasts.places();
  expect(took()).toEqual(["again"]);
  // It is not the web view's to show any more.
  expect(drawn()).toBeUndefined();
  toasts.places();
  expect(took()).toEqual([]);
  // Nor for a toast that waited once another took its place.
  around.room = false;
  toasts.tells(toast(3));
  toasts.tells(null);
  around.room = true;
  toasts.tells(toast(4));
  took();
  toasts.tells(null);
  expect(took()).toEqual(["quiet", "clear"]);
  // One that was shown and is over leaves nothing to ask.
  toasts.tells(toast(2));
  toasts.tells(null);
  took();
  toasts.places();
  expect(took()).toEqual([]);
});

test("wtoast_02: a page that cannot be seen answers nothing for a toast until it can", () => {
  const { page: around, toasts, drawn, took } = page();
  around.visible = false;
  toasts.tells(toast(1));
  expect(drawn()).toBeUndefined();
  expect(took()).toEqual([]);
  around.visible = true;
  toasts.places();
  expect(took()).toEqual(["says 1", "toast_shown 1", "over"]);
});

test("wtoast_02: a toast that shows as the connection is lost goes when its time is over by the page's clock", () => {
  const { page: around, toasts, drawn, took } = page();
  toasts.tells(toast(1, { remaining_ms: 2500 }));
  jest.advanceTimersByTime(1000);
  took();
  around.lost = true;
  toasts.loses();
  // Neither of its buttons does anything, and the user is told so.
  toasts.tapped();
  toasts.dismissed();
  expect(took()).toEqual(["thrown", "thrown"]);
  jest.advanceTimersByTime(1499);
  expect(drawn()).toBe(1);
  expect(took()).toEqual([]);
  jest.advanceTimersByTime(1);
  expect(drawn()).toBeUndefined();
  expect(took()).toEqual(["quiet", "clear"]);
  // Nothing of it is kept.
  toasts.tapped();
  expect(took()).toEqual([]);
});

test("wtoast_02: its time counts from when it was first shown here", () => {
  const { page: around, toasts, drawn } = page();
  toasts.tells(toast(1));
  jest.advanceTimersByTime(1000);
  around.room = false;
  toasts.places();
  around.room = true;
  toasts.places();
  jest.advanceTimersByTime(1000);
  toasts.loses();
  jest.advanceTimersByTime(999);
  expect(drawn()).toBe(1);
  jest.advanceTimersByTime(1);
  expect(drawn()).toBeUndefined();
});

test("wtoast_02: the bar may take the spot of the toast that shows, which then goes and is not answered for", () => {
  const { page: around, toasts, drawn, took } = page();
  toasts.tells(toast(1));
  toasts.loses();
  took();
  toasts.places();
  expect(drawn()).toBe(1);
  around.room = false;
  toasts.places();
  expect(took()).toEqual(["quiet", "clear"]);
  around.lost = true;
  toasts.tapped();
  expect(took()).toEqual([]);
  around.room = true;
  toasts.places();
  jest.advanceTimersByTime(3000);
  expect(drawn()).toBeUndefined();
  expect(took()).toEqual([]);
});

test("wtoast_02: nothing that waited is shown once the connection is lost, nor after it", () => {
  const { page: around, toasts, drawn, took } = page();
  around.room = false;
  toasts.tells(toast(1));
  took();
  toasts.loses();
  around.room = around.lost = true;
  toasts.places();
  toasts.tapped();
  expect(took()).toEqual([]);
  // Another connection is there, and the page asks nothing for the old one's sake.
  toasts.clear();
  toasts.places();
  expect(drawn()).toBeUndefined();
  expect(took()).toEqual([]);
});

test("wtoast_02: a page that was to ask again asks nothing of the next connection", () => {
  const { page: around, toasts, took } = page();
  around.room = false;
  toasts.tells(toast(1));
  toasts.tells(null);
  took();
  toasts.clear();
  around.room = true;
  toasts.places();
  expect(took()).toEqual([]);
});

test("wtoast_02: cleared, it shows nothing, tells nobody, and the next connection's toasts are shown and said", () => {
  const { toasts, drawn, took } = page();
  toasts.tells(toast(7));
  toasts.loses();
  // An attempt to connect that failed.
  toasts.loses();
  took();
  toasts.clear();
  expect(drawn()).toBeUndefined();
  expect(toasts.shown).toBe(false);
  expect(took()).toEqual(["quiet"]);
  toasts.tells(toast(1, { text: "toast 7" }));
  expect(took()).toEqual(["says 1", "toast_shown 1", "over"]);
  // The time of the one before is nothing to it.
  jest.advanceTimersByTime(3000);
  expect(drawn()).toBe(1);
});

test("a toast's words are its session's name in its colour, and what comes after it", () => {
  const api = row("b/a", { name: "api", colour: "red" });
  expect(texts(toast(1, { text: "api • cargo build" }), api)).toEqual({ name: "api", colour: "#e06c75", rest: "cargo build" });
  // A session whose name is not what the toast begins with colours nothing.
  const plain = { name: "", colour: "", rest: "api • cargo build" };
  expect(texts(toast(1, { text: "api • cargo build" }), row("b/a", { name: "ap", colour: "red" }))).toEqual(plain);
  expect(texts(toast(1, { text: "api • cargo build" }), row("b/a"))).toEqual(plain);
  expect(texts(toast(1, { text: "api • cargo build" }), undefined)).toEqual(plain);
});

test("#1427: a toast says what happened to its session, which its colour tells too, unless the web monitor says more", () => {
  const second = (kind: Toast["kind"], detail: string | null = null) => detailed({ kind, detail });
  expect([second("attention"), second("failed"), second("succeeded")]).toEqual(["Needs attention", "Failed", "Succeeded"]);
  // The words of every other kind say it.
  expect([second("copy"), second("link"), second("announcement")]).toEqual(["", "", ""]);
  expect([second("failed", "exit 2"), second("copy", "2 lines")]).toEqual(["exit 2", "2 lines"]);
});

test("only attention and an announcement interrupt a screen reader", () => {
  const kinds = ["attention", "announcement", "failed", "succeeded", "copy", "overflow", "notice", "hint", "unconfirmed"] as const;
  expect(kinds.filter(urgent)).toEqual(["attention", "announcement"]);
});

test("a link toast has the colour of the label that its relay's rows show, and no other toast has one of its own", () => {
  const link = (state: string | null) => tint(toast(1, { kind: "link", session: null, machine: "laptop", state }));
  expect(link("link_lost")).toBe("#d58b91");
  expect(link("relay_full")).toBe("#8d94a3");
  expect(link("upgrade")).toBe("#c795da");
  expect(link("pair_again")).toBe("#c8ccd6");
  // A state that the page does not know leaves the colour of a notice.
  expect(link("later")).toBe("");
  expect(link(null)).toBe("");
  expect(tint(toast(1, { kind: "notice", state: "link_lost" }))).toBe("");
  expect(tint(toast(1))).toBe("");
});
