// WTERM-05 of the web monitor acceptance documents, in the page's logic:
// which keys the terminal reads itself, and what is sent of a text that an
// input method or an on-screen keyboard makes and changes. The field is a
// plain object that each test changes as a browser would. That the browser's
// events come so is the Page layer's (crates/climon2-e2e/browser).
import { expect, test } from "bun:test";
import { Typing } from "../src/typing";

const DEL = "\x7f";

/** A typing into a field, and what it sent since that was last read. */
function field(mac = false, awaits = () => false) {
  const at = { value: "", selectionStart: 0, selectionEnd: 0 };
  const sent: string[] = [];
  let empties = false;
  const sends = (text: string) => {
    sent.push(text);
    if (empties) {
      at.value = "";
    }
  };
  const typing = new Typing(at, (text) => sends(text), mac, awaits);
  const holds = (value: string) =>
    Object.assign(at, { value, selectionStart: value.length, selectionEnd: value.length });
  return {
    at,
    typing,
    sent: () => sent.splice(0),
    holds,
    /** Whoever takes what is sent empties the field from now on. */
    empties: () => {
      empties = true;
    },
    /** One change, after which the field holds `value`. */
    changes(value: string, kind = "insertText") {
      typing.begins(kind);
      holds(value);
      typing.changed();
      return sent.splice(0);
    },
    /** A composition, in which the field holds each of `values` in turn. */
    composes(...values: string[]) {
      typing.composes(true);
      for (const value of values) {
        typing.begins("insertCompositionText");
        holds(value);
        typing.changed();
      }
      expect(sent).toEqual([]);
      typing.composes(false);
      return sent.splice(0);
    },
  };
}

test("Ctrl+V is left to the browser, which pastes, but on a Mac", () => {
  const held = { keyCode: 86, ctrlKey: true };
  for (const [name, about, read] of [
    ["v", held, false],
    // Caps Lock, and a layout with other letters on its keys.
    ["V", held, false],
    ["м", held, false],
    ["v", { keyCode: 86 }, true],
    ["c", { keyCode: 67, ctrlKey: true }, true],
    ["v", { ...held, altKey: true }, true],
    ["v", { ...held, metaKey: true }, true],
    ["V", { ...held, shiftKey: true }, true],
  ] as const) {
    expect([name, about, field().typing.pressed(key(name, about))]).toEqual([name, about, read]);
    // There Cmd+V pastes, and Ctrl+V is the program's.
    expect(field(true).typing.pressed(key(name, about))).toBe(true);
  }
});

/** A key as the browser tells of it. */
function key(key: string, about: object = {}) {
  const none = { ctrlKey: false, altKey: false, metaKey: false, shiftKey: false };
  return { key, keyCode: 65, isComposing: false, ...none, ...about };
}

test("the terminal reads each key itself, but those that an input method took", () => {
  const { typing } = field();
  for (const read of [key("a"), key("Enter", { keyCode: 13 }), key("c", { ctrlKey: true })]) {
    expect(typing.pressed(read)).toBe(true);
  }
  expect(typing.pressed(key("Unidentified", { keyCode: 229 }))).toBe(false);
  expect(typing.pressed(key("Enter", { isComposing: true }))).toBe(false);
  // A modifier that gives nothing by itself, after which the terminal
  // would wait for the character of the next key.
  expect(typing.pressed(key("AltGraph", { keyCode: 225 }))).toBe(false);
});

test("after a dead key the next character is the browser's to make, and no other key is", () => {
  const { typing } = field();
  expect(typing.pressed(key("Dead"))).toBe(false);
  for (const other of [
    key("Shift"),
    key("ArrowLeft"),
    key("c", { ctrlKey: true }),
    key("c", { altKey: true }),
    key("c", { metaKey: true }),
  ]) {
    expect(typing.pressed(other)).toBe(true);
  }
  expect(typing.pressed(key("é"))).toBe(false);
  expect(typing.pressed(key("é"))).toBe(true);
});

test("what the terminal took of a key is not for the field too", () => {
  const { typing } = field();
  expect(typing.taken).toBe(false);
  typing.pressed(key("Q"));
  expect(typing.taken).toBe(false);
  typing.took();
  expect(typing.taken).toBe(true);
  // Each key is judged by itself.
  typing.pressed(key("F13"));
  expect(typing.taken).toBe(false);
});

test("text is sent as it is added, with a carriage return for each line end", () => {
  const { changes, at } = field();
  expect(changes("a")).toEqual(["a"]);
  expect(changes("a日本")).toEqual(["日本"]);
  expect(changes("a日本")).toEqual([]);
  expect(changes("a日本x\r\ny\nz")).toEqual(["x\ry\rz"]);
  expect(at.value).toBe("a日本x\r\ny\nz");
  // A line that is ended is no more to be corrected.
  expect(changes("a日本x\r\ny\nz\n")).toEqual(["\r"]);
  expect(at.value).toBe("");
  expect(changes("b")).toEqual(["b"]);
});

test("a correction takes back what it changes, one character for each that is seen", () => {
  for (const [before, after, sent] of [
    ["teh", "the", `${DEL}${DEL}he`],
    ["hello", "help", `${DEL}${DEL}p`],
    ["hello ", "hello", DEL],
    ["ab", "", `${DEL}${DEL}`],
    ["the cat", "The cat", `${DEL.repeat(7)}The cat`],
    // Two units of the browser's text, an accent of its own, and a joiner.
    ["a😀", "a", DEL],
    ["😀", "😁", `${DEL}😁`],
    ["e\u0301", "e", `${DEL}e`],
    ["e", "e\u0301", `${DEL}e\u0301`],
    ["👩\u200d💻", "", `${DEL}${DEL}`],
    ["\u0301a", "\u0301", DEL],
    ["\u0301\u0302", "", DEL],
  ]) {
    const { changes } = field();
    changes(before);
    expect([before, after, changes(after)]).toEqual([before, after, [sent]]);
  }
});

test("a composition is sent once, as it ended, and what it took up again is corrected", () => {
  const { composes, changes, typing, sent, holds } = field();
  expect(composes("に", "にほ", "日本")).toEqual(["日本"]);
  // A browser that tells of the last change after the end tells nothing new.
  typing.changed();
  expect(sent()).toEqual([]);
  expect(composes("日本語")).toEqual(["語"]);
  expect(composes("日本語x", "日本語")).toEqual([]);
  expect(changes("日本語 ")).toEqual([" "]);
  expect(composes("日本人", "日本人 ")).toEqual([`${DEL}${DEL}人 `]);
  // One that changes the field only after it ended.
  typing.composes(true);
  typing.composes(false);
  expect(sent()).toEqual([]);
  holds("日本人 é");
  typing.changed();
  expect(sent()).toEqual(["é"]);
});

test("a word that the browser selects and changes is corrected, not typed anew", () => {
  const { at, changes } = field();
  changes("teh");
  Object.assign(at, { selectionStart: 0, selectionEnd: 3 });
  expect(changes("the", "insertReplacementText")).toEqual([`${DEL}${DEL}he`]);
});

test("a change that the browser does not say before is sent all the same", () => {
  const { typing, holds, sent } = field();
  for (const text of ["a", "b"]) {
    holds(text);
    typing.changed();
    expect(sent()).toEqual([text]);
    typing.took();
  }
});

test("a key that the terminal took ends what the field may correct", () => {
  const { changes, typing, at } = field();
  changes("teh");
  typing.took();
  expect(at.value).toBe("");
  expect(changes("the")).toEqual(["the"]);
});

test("what another put into the field was not typed: not sent, and not taken back", () => {
  const { at, changes, composes, typing, sent } = field();
  changes("typed");
  // The terminal puts the text that is selected in the field, and selects it.
  const selects = () => Object.assign(at, { value: "on screen", selectionStart: 0, selectionEnd: 9 });
  selects();
  expect(changes("x")).toEqual(["x"]);
  selects();
  expect(composes("に", "日")).toEqual(["日"]);
  // Part of it is selected, so the rest stays.
  Object.assign(at, { value: "on screen", selectionStart: 2, selectionEnd: 5 });
  expect(changes("onreen!")).toEqual(["!"]);
  // The terminal empties the field when it loses the keyboard.
  at.value = "";
  expect(changes("y")).toEqual(["y"]);
  // Deleting what is selected is a key for the program.
  selects();
  typing.begins("deleteContentBackward");
  Object.assign(at, { value: "", selectionStart: 0, selectionEnd: 0 });
  typing.changed();
  expect(sent()).toEqual([DEL]);
});

test("deleting backwards in an empty field is a key, and any other change of nothing is not", () => {
  const { typing, sent, changes } = field();
  typing.begins("deleteContentBackward");
  expect(sent()).toEqual([DEL]);
  typing.begins("deleteContentForward");
  typing.begins("insertText");
  expect(sent()).toEqual([]);
  // With text in the field, the change says what is deleted.
  changes("ab");
  expect(changes("a", "deleteContentBackward")).toEqual([DEL]);
  typing.composes(true);
  typing.begins("deleteContentBackward");
  expect(sent()).toEqual([]);
});

test("a character that is awaited as a key is sent while it is composed, and the rest as it comes", () => {
  let awaits = true;
  const { typing, holds, sent } = field(false, () => awaits);
  const composes = (value: string) => {
    typing.begins("insertCompositionText");
    holds(value);
    typing.changed();
    return sent();
  };
  typing.composes(true);
  expect(typing.composing).toBe(true);
  expect(composes("c")).toEqual(["c"]);
  expect(typing.composing).toBe(false);
  awaits = false;
  expect(composes("ca")).toEqual(["a"]);
  expect(composes("co")).toEqual([`${DEL}o`]);
  typing.composes(false);
  expect(sent()).toEqual([]);
  // The next word is composed as ever.
  typing.composes(true);
  expect(composes("cop")).toEqual([]);
  typing.composes(false);
  expect(sent()).toEqual(["p"]);
});

test("a field that was emptied by what took the text holds nothing to correct", () => {
  const { typing, changes, empties, sent } = field();
  empties();
  expect(changes("c")).toEqual(["c"]);
  typing.composes(true);
  typing.composes(false);
  expect(sent()).toEqual([]);
  expect(changes("d")).toEqual(["d"]);
});
