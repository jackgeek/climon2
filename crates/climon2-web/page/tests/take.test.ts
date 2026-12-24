// WSEL-01 and WSEL-09 of the web monitor acceptance documents, in the page's
// logic: when the page shows the take control screen, what it says there,
// and that Take control acts once however often it is pressed. Each
// expectation is written from the web view protocol's pages for `selection`
// and `session_take_control`.
import { expect, test } from "bun:test";
import type { Selection } from "../src/messages";
import { TakeControl } from "../src/take";

const ELSEWHERE = "This session is being viewed elsewhere.";

function selection(rest: Partial<Selection> = {}): Selection {
  const taken = { session: "b/a", view: "placeholder", control: "not_controlling" } as const;
  return { type: "selection", ...taken, message: ELSEWHERE, older_omitted: false, ...rest };
}

/** A take control screen, and the sessions it asked for: the first request is number 1. */
function screen() {
  const asked: string[] = [];
  return { take: new TakeControl((session) => asked.push(session)), asked };
}

test("WSEL-01: the take control screen is shown for a placeholder alone, with the web monitor's words", () => {
  const { take } = screen();
  expect(take.screen(selection())).toEqual({ says: ELSEWHERE, armed: true });
  const here = "This session is not controlled here.";
  expect(take.screen(selection({ message: here }))).toEqual({ says: here, armed: true });
  expect(take.screen(selection({ message: null }))).toEqual({ says: "", armed: true });
  for (const view of ["none", "live", "history", "empty", "too_large"] as const) {
    expect(take.screen(selection({ view }))).toBeUndefined();
  }
  expect(take.screen(selection({ session: null }))).toBeUndefined();
  expect(take.screen(undefined)).toBeUndefined();
});

test("WSEL-09: Take control asks once for what the web monitor said, however often it is pressed", () => {
  const { take, asked } = screen();
  const lost = selection();
  for (let pressed = 0; pressed < 3; pressed += 1) {
    take.press(lost);
  }
  expect(asked).toEqual(["b/a"]);
  expect(take.screen(lost)).toEqual({ says: ELSEWHERE, armed: false });

  // The web monitor says how the session stands now: it can be asked again.
  const again = selection();
  expect(take.screen(again)).toEqual({ says: ELSEWHERE, armed: true });
  take.press(again);
  take.press(again);
  expect(asked).toEqual(["b/a", "b/a"]);
});

test("WSEL-09: a press on anything but the take control screen asks for nothing", () => {
  const { take, asked } = screen();
  take.press(undefined);
  take.press(selection({ view: "live", control: "controlling" }));
  take.press(selection({ view: "none", session: null }));
  take.press(selection({ session: null }));
  expect(asked).toEqual([]);
  // It was no press of the screen that is shown next.
  const lost = selection();
  expect(take.screen(lost)?.armed).toBe(true);
});

test("WSEL-09: a press whose result comes with no new word of the session can be pressed again", () => {
  const { take, asked } = screen();
  const lost = selection();
  for (let pressed = 0; pressed < 3; pressed += 1) {
    take.press(lost);
  }
  expect(asked).toEqual(["b/a"]);
  // The result of another request is not this press's.
  take.answered(2);
  expect(take.screen(lost)?.armed).toBe(false);
  // Its own result, whatever it says: the web monitor said nothing new.
  take.answered(1);
  expect(take.screen(lost)).toEqual({ says: ELSEWHERE, armed: true });
  take.press(lost);
  take.press(lost);
  expect(asked).toEqual(["b/a", "b/a"]);
  expect(take.screen(lost)?.armed).toBe(false);
});

test("WSEL-09: a result that comes late is for no press but its own", () => {
  const { take, asked } = screen();
  const lost = selection();
  take.press(lost);
  // The web monitor says how the session stands, and the user presses again.
  const again = selection();
  take.press(again);
  expect(asked).toEqual(["b/a", "b/a"]);
  // The first press's result: the second still waits for its own.
  take.answered(1);
  expect(take.screen(again)?.armed).toBe(false);
  take.press(again);
  expect(asked).toEqual(["b/a", "b/a"]);
  take.answered(2);
  expect(take.screen(again)?.armed).toBe(true);
  // A result with no press waiting changes nothing.
  take.answered(2);
  take.answered(1);
  expect(take.screen(again)?.armed).toBe(true);
  expect(take.screen(lost)?.armed).toBe(true);
});
