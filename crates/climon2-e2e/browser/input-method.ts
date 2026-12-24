// An input method, an on-screen keyboard and a clipboard, as far as a page
// can tell them from its events. Playwright drives none of the three, so
// this gives the field that has the keyboard focus the events that they
// bring, and changes its text as the browser would:
//
// - UI Events (https://www.w3.org/TR/uievents/), "Input Method Editors",
//   "Dead keys" and "Composition Events", for a composition and its order;
// - Input Events Level 2 (https://www.w3.org/TR/input-events-2/), "inputType",
//   for what an input method inserts, replaces and deletes;
// - UI Events, "Determine keydown / keyup keyCode", for the key code 229 of a
//   key that an input method took.
//
// So a test with it holds what the page makes of those events, and not that
// a given keyboard sends them.
import type { Page } from "@playwright/test";

/** One thing that the user does, or that the keyboard does by itself. */
export type Step =
  /** A key that the input method took: the page learns only that there was one. */
  | { taken: true }
  /** A key of a keyboard, which gives `text` unless the page takes the key. */
  | { key: string; code: number; text?: string }
  /** `insert` takes the place of the last `over` characters of the field, as one change of `kind`. */
  | { insert: string; over?: number; kind?: string }
  /** The last `erase` characters are deleted, or nothing when there are none. */
  | { erase: number }
  /**
   * A composition over the last `over` characters, which shows each text of
   * `compose` in turn. Its last text stays in the field.
   */
  | { compose: string[]; over?: number };

/** Does `steps` in the field of `page` that has the keyboard focus. */
export function does(page: Page, steps: Step[]): Promise<void> {
  return page.evaluate((steps) => {
    const field = document.activeElement as HTMLTextAreaElement;
    const init = { bubbles: true, cancelable: true, composed: true };
    const key = (type: string, key: string, code: number, character = 0) => {
      const event = new KeyboardEvent(type, { ...init, key });
      // The fields that browsers fill and leave out of what a script may state.
      for (const [name, value] of Object.entries({
        keyCode: character || code,
        which: character || code,
        charCode: character,
      })) {
        Object.defineProperty(event, name, { value });
      }
      return field.dispatchEvent(event);
    };
    /** Puts `text` in the place of the last `over` characters. */
    const edit = (inputType: string, text: string | null, over: number, isComposing = false) => {
      const about = { ...init, inputType, data: text, isComposing };
      if (!field.dispatchEvent(new InputEvent("beforeinput", about))) {
        return;
      }
      // What is selected is replaced, as by anything that is typed.
      const from = over > 0 ? Math.max(field.value.length - over, 0) : field.selectionStart;
      if (from === field.selectionEnd && !text) {
        return;
      }
      field.setRangeText(text ?? "", from, field.selectionEnd, "end");
      field.dispatchEvent(new InputEvent("input", { ...about, cancelable: false }));
    };
    const composition = (type: string, data: string) =>
      field.dispatchEvent(new CompositionEvent(type, { ...init, data }));
    for (const step of steps) {
      if ("taken" in step) {
        key("keydown", "Unidentified", 229);
      } else if ("key" in step) {
        const { text = "" } = step;
        if (key("keydown", step.key, step.code) && text) {
          if (key("keypress", text, step.code, text.charCodeAt(0))) {
            edit("insertText", text, 0);
          }
        }
        key("keyup", step.key, step.code);
      } else if ("insert" in step) {
        edit(step.kind ?? "insertText", step.insert, step.over ?? 0);
      } else if ("erase" in step) {
        edit("deleteContentBackward", null, step.erase);
      } else {
        let over = step.over ?? 0;
        composition("compositionstart", over ? field.value.slice(-over) : "");
        for (const text of step.compose) {
          composition("compositionupdate", text);
          edit("insertCompositionText", text, over, true);
          over = text.length;
        }
        composition("compositionend", step.compose.at(-1) ?? "");
      }
    }
  }, steps);
}

/** Gives the field that has the keyboard focus a paste of `text`, with every character as it is. */
export function pastes(page: Page, text: string): Promise<void> {
  return page.evaluate((text) => {
    const clipboardData = new DataTransfer();
    const paste = new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true });
    // Firefox makes the event a clipboard of its own, which is empty.
    paste.clipboardData?.setData("text/plain", text);
    document.activeElement?.dispatchEvent(paste);
  }, text);
}
