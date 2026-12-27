// WTERM-05 of the web monitor acceptance documents: what the user types,
// pastes and does with the mouse reaches the program as the bytes that a
// terminal sends for it, each once. The program keeps every byte it reads,
// and each expectation is written here by hand. Where no real input method
// or on-screen keyboard can be driven, ../input-method.ts gives the page the
// browser events that one brings.
import type { Page } from "@playwright/test";
import { drawing, drawn } from "../drawn";
import type { Clocks } from "../harness";
import { expect, test } from "../harness";
import { does, pastes } from "../input-method";
import type { Program } from "../program";
import { draws, shown } from "../shown";

const DEL = "\x7f";

/** What `program` was typed so far, to which each step of a test adds. */
class Typed {
  private all = "";

  constructor(private readonly program: Program) {}

  /** Waits until the program was typed `more` as well, and nothing else. */
  async gets(more: string): Promise<void> {
    this.all += more;
    await this.program.gets(this.all);
  }
}

/** The middle of the cell at `row` and `column`, counted from 0, in the window of `page`. */
async function cell(page: Page, row: number, column: number): Promise<[number, number]> {
  const { columns, rows } = await drawn(page);
  const box = await page.locator("#terminal .xterm-screen").boundingBox();
  if (!box) {
    throw new Error("the terminal is not shown");
  }
  return [
    box.x + ((column + 0.5) * box.width) / columns,
    box.y + ((row + 0.5) * box.height) / rows.length,
  ];
}

test("WTERM-05: each key is sent once, as the program asked for it, and a held key again and again @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const typed = new Typed(program);
  const { keyboard } = page;
  // A few keys at a time: the client library has at most 16 requests that
  // the session has not answered, and refuses what is typed past them.
  for (const text of ["ls -L ", "'A;b' ", "| ~{}"]) {
    await keyboard.type(text);
    await typed.gets(text);
  }
  for (const [key, bytes] of [
    ["Enter", "\r"],
    ["Tab", "\t"],
    ["Shift+Tab", "\x1b[Z"],
    ["Backspace", DEL],
    ["Escape", "\x1b"],
    ["Delete", "\x1b[3~"],
    ["Home", "\x1b[H"],
    ["ArrowUp", "\x1b[A"],
    ["Control+ArrowRight", "\x1b[1;5C"],
    ["F1", "\x1bOP"],
    ["F5", "\x1b[15~"],
    ["Control+c", "\x03"],
    ["Control+Space", "\x00"],
  ]) {
    await keyboard.press(key);
    await typed.gets(bytes);
  }
  // The second and the third press are the keyboard's own repeats.
  for (const [key, bytes] of [["a", "a"], ["Q", "Q"], ["ArrowDown", "\x1b[B"]]) {
    await keyboard.down(key);
    await keyboard.down(key);
    await keyboard.down(key);
    await keyboard.up(key);
    await typed.gets(bytes.repeat(3));
  }
  // Application cursor keys.
  await draws(page, clocks, program, "\x1b[?1h");
  await keyboard.press("ArrowUp");
  await typed.gets("\x1bOA");
  await draws(page, clocks, program, "\x1b[?1l");
  await keyboard.press("ArrowUp");
  await typed.gets("\x1b[A");
});

test("WTERM-05: a dead key, an emoji and a character no key has are each sent once @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const typed = new Typed(program);
  // A dead key whose next key gives the letter with its accent.
  await does(page, [
    { key: "Dead", code: 222 },
    { key: "é", code: 69, text: "é" },
  ]);
  await typed.gets("é");
  // The same with Shift held for the letter, and one that gives two characters.
  await does(page, [
    { key: "Dead", code: 222 },
    { key: "Shift", code: 16 },
    { key: "É", code: 69, text: "É" },
  ]);
  await typed.gets("É");
  // The same where the browser composes it, and then a key that types nothing.
  await does(page, [
    { key: "Dead", code: 222 },
    { compose: ["´", "é"] },
    { key: "ArrowLeft", code: 37 },
  ]);
  await typed.gets("é\x1b[D");
  // A modifier for a third character of a key, let go again.
  await does(page, [
    { key: "AltGraph", code: 225 },
    { key: "ArrowLeft", code: 37 },
  ]);
  await typed.gets("\x1b[D");
  // Text that comes with no key, as an emoji panel gives it.
  for (const text of ["😀", "👩‍💻", "ß", "日本"]) {
    await page.keyboard.insertText(text);
    await typed.gets(text);
  }
  // Nothing of it is left in the terminal's field, or sent again.
  await page.keyboard.type("Xy");
  await page.keyboard.press("Enter");
  await typed.gets("Xy\r");
});

test("WTERM-05: an input method's text is sent once, when it is chosen @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const typed = new Typed(program);
  await does(page, [{ taken: true }, { compose: ["に", "にほ", "にほん", "日本"] }]);
  await typed.gets("日本");
  // Another at once, a letter of the keyboard's own, and Enter.
  await does(page, [
    { taken: true },
    { compose: ["ご", "語"] },
    { taken: true },
    { insert: "1" },
    { compose: ["한", "한글"] },
    { key: "Enter", code: 13 },
  ]);
  await typed.gets("語1한글\r");
  // One that is given up sends nothing.
  await does(page, [{ taken: true }, { compose: ["に", ""] }]);
  await page.keyboard.type("x");
  await typed.gets("x");
});

test("WTERM-05: text that is being composed is shown where it will be typed, until it is sent @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  await draws(page, clocks, program, "\x1b[4;8H");
  const composing = page.locator("#terminal .composition-view");
  const of = (type: string, data: string) =>
    page.evaluate(
      ({ type, data }) => {
        document.activeElement?.dispatchEvent(
          new CompositionEvent(type, { data, bubbles: true, cancelable: true }),
        );
      },
      { type, data },
    );
  await of("compositionstart", "");
  await of("compositionupdate", "にほ");
  await expect(composing).toBeVisible();
  await expect(composing).toHaveText("にほ");
  const [x, y] = await cell(page, 3, 7);
  const box = await composing.boundingBox();
  expect(box && x > box.x && x < box.x + box.width && y > box.y && y < box.y + box.height).toBe(true);
  await of("compositionend", "");
  await expect(composing).toBeHidden();
});

test("WTERM-05: Chromium's own input method support sends a composition once @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const typed = new Typed(program);
  // The composition and its events are the browser's own here: the protocol
  // of its developer tools stands in for the input method alone.
  const tools = await page.context().newCDPSession(page);
  const composes = (text: string, replaces: object = {}) =>
    tools.send("Input.imeSetComposition", {
      text,
      selectionStart: text.length,
      selectionEnd: text.length,
      ...replaces,
    });
  for (const text of ["に", "にほん", "日本"]) {
    await composes(text);
  }
  await tools.send("Input.insertText", { text: "日本" });
  await typed.gets("日本");
  await composes("´");
  await tools.send("Input.insertText", { text: "é" });
  await typed.gets("é");
  // The keyboard takes up a word again that was sent.
  await composes("hallo");
  await tools.send("Input.insertText", { text: "hallo" });
  await typed.gets("hallo");
  await composes("hello", { replacementStart: 3, replacementEnd: 8 });
  await tools.send("Input.insertText", { text: "hello" });
  await typed.gets(`${DEL.repeat(4)}ello`);
  await page.keyboard.press("Enter");
  await typed.gets("\r");
});

test("WTERM-05: the on-screen keyboard's own corrections change what was typed @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const typed = new Typed(program);
  // One that sends each letter, and then puts another word in its place.
  await does(page, [
    ...[..."teh"].flatMap((insert) => [{ taken: true } as const, { insert }]),
    { insert: "the", over: 3, kind: "insertReplacementText" },
    { taken: true },
    { insert: " " },
  ]);
  await typed.gets(`teh${DEL}${DEL}he `);
  // One that composes each word, and takes the last up again.
  await does(page, [
    { taken: true },
    { compose: ["h", "he", "hel", "hello"] },
    { taken: true },
    { insert: " " },
    { taken: true },
    { erase: 1 },
    { taken: true },
    { compose: ["hell", "help"], over: 5 },
  ]);
  await typed.gets(`hello ${DEL}${DEL}${DEL}p`);
  // A character that takes two units of the browser's text is one.
  await does(page, [{ insert: "😀" }, { taken: true }, { erase: 2 }]);
  await typed.gets(`😀${DEL}`);
  // A key that moved the cursor, or ended the line, ends what may be corrected.
  await does(page, [{ key: "Enter", code: 13 }, { taken: true }, { erase: 0 }, { insert: "x" }]);
  await typed.gets(`\r${DEL}x`);
});

test("WTERM-05: a paste is bracketed as the program asked, with a carriage return for each line end @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const typed = new Typed(program);
  const text = "one\r\ntwo\nthree\rfour\t日本 😀\n";
  const sent = "one\rtwo\rthree\rfour\t日本 😀\r";
  await pastes(page, text);
  await typed.gets(sent);
  await draws(page, clocks, program, "\x1b[?2004h");
  await pastes(page, text);
  await typed.gets(`\x1b[200~${sent}\x1b[201~`);
  // Nothing in it ends the paste, or is a key: controls are left out.
  await pastes(page, "a\x1b[201~b\x03c\x9bd\x7f");
  await typed.gets("\x1b[200~a[201~bcd\x1b[201~");
  await page.keyboard.type("k");
  await typed.gets("k");
  await draws(page, clocks, program, "\x1b[?2004l");
  await pastes(page, "x\ny");
  await typed.gets("x\ry");
});

test("WTERM-05: Ctrl+V and the browser's own key for a paste paste from the clipboard @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const typed = new Typed(program);
  await draws(page, clocks, program, "\x1b[?2004h");
  await page.evaluate(() => {
    const scratch = document.createElement("textarea");
    scratch.id = "scratch";
    // It takes no room from the terminal, which keeps its size.
    scratch.style.position = "fixed";
    document.body.append(scratch);
  });
  await page.locator("#scratch").fill("from\nthe clipboard");
  await page.locator("#scratch").press("ControlOrMeta+a");
  await page.locator("#scratch").press("ControlOrMeta+x");
  await expect(page.locator("#scratch")).toHaveValue("");
  await page.evaluate(() => document.getElementById("scratch")?.remove());
  await page.locator("#terminal textarea").focus();
  for (const key of ["Shift+Insert", "Control+v"]) {
    await page.keyboard.press(key);
    await typed.gets("\x1b[200~from\rthe clipboard\x1b[201~");
  }
});

test("WTERM-05: the mouse is reported as the program asked, and not when it did not @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const typed = new Typed(program);
  const { mouse } = page;
  const moves = async (row: number, column: number) => mouse.move(...(await cell(page, row, column)));
  const drags = async () => {
    await moves(2, 5);
    await mouse.down();
    await moves(3, 7);
    await mouse.up();
    await moves(4, 1);
  };
  await drags();
  await page.keyboard.type("0");
  await typed.gets("0");
  // Presses alone, in the older form and in the form with no limit on the size.
  await draws(page, clocks, program, "\x1b[?1000h");
  await drags();
  await typed.gets("\x1b[M &#\x1b[M#($");
  await draws(page, clocks, program, "\x1b[?1006h");
  await drags();
  await typed.gets("\x1b[<0;6;3M\x1b[<0;8;4m");
  await moves(2, 5);
  await mouse.wheel(0, -100);
  await typed.gets("\x1b[<64;6;3M");
  // Moves with a button held.
  await draws(page, clocks, program, "\x1b[?1002h");
  await drags();
  await typed.gets("\x1b[<0;6;3M\x1b[<32;8;4M\x1b[<0;8;4m");
  // Every move.
  await draws(page, clocks, program, "\x1b[?1003h");
  await drags();
  await typed.gets("\x1b[<35;6;3M\x1b[<0;6;3M\x1b[<32;8;4M\x1b[<0;8;4m\x1b[<35;2;5M");
  await draws(page, clocks, program, "\x1b[?1003l\x1b[?1006l");
  await drags();
  await page.keyboard.type("1");
  await typed.gets("1");
});

/** Has the program watch every press and drag, and drags with Shift over `alpha beta`. */
async function dragsWithShift(page: Page, clocks: Clocks, program: Program): Promise<Typed> {
  await draws(page, clocks, program, "alpha beta\x1b[?1002h\x1b[?1006h");
  const { keyboard, mouse } = page;
  await mouse.move(...(await cell(page, 0, 0)));
  await keyboard.down("Shift");
  await mouse.down();
  await mouse.move(...(await cell(page, 0, 3)));
  await mouse.move(...(await cell(page, 0, 5)));
  await mouse.up();
  await keyboard.up("Shift");
  await drawing(clocks, "the selection", async () =>
    (await page.locator("#terminal .xterm-selection div").count()) > 0 ? true : undefined,
  );
  // What the browser would copy of the terminal is what is selected.
  const selected = await page.evaluate(() => {
    const clipboardData = new DataTransfer();
    const copy = new ClipboardEvent("copy", { clipboardData, bubbles: true, cancelable: true });
    document.querySelector("#terminal textarea")?.dispatchEvent(copy);
    return copy.clipboardData?.getData("text/plain");
  });
  expect(selected).toMatch(/^alpha ?$/);
  // Without Shift the program is told, so it was told nothing before.
  const typed = new Typed(program);
  await mouse.move(...(await cell(page, 2, 5)));
  await mouse.down();
  await mouse.up();
  await typed.gets("\x1b[<0;6;3M\x1b[<0;6;3m");
  return typed;
}

test("WTERM-05: a drag with Shift selects text, and the program is told nothing of it @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const typed = await dragsWithShift(page, clocks, program);
  // What is selected is no part of what an input method types next.
  await draws(page, clocks, program, "alpha beta");
  await page.keyboard.down("Shift");
  await page.mouse.move(...(await cell(page, 0, 0)));
  await page.mouse.down();
  await page.mouse.move(...(await cell(page, 0, 5)));
  await page.mouse.up();
  await page.keyboard.up("Shift");
  await does(page, [{ taken: true }, { compose: ["に", "日"] }]);
  await typed.gets("日");
});

test("WTERM-05: a drag with Shift selects text on a Mac too @all", async ({ page, web, clocks, used }) => {
  // The page and xterm.js read the platform's name, and nothing else says Mac here.
  await page.addInitScript(() => {
    Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" });
  });
  const program = await shown(page, web, clocks, used);
  const typed = await dragsWithShift(page, clocks, program);
  // Ctrl+V is the program's there, where Cmd+V pastes.
  await page.keyboard.press("Control+v");
  await typed.gets("\x16");
  // Option is the program's: it selects nothing.
  await page.keyboard.down("Alt");
  await page.mouse.move(...(await cell(page, 0, 0)));
  await page.mouse.down();
  await page.mouse.up();
  await page.keyboard.up("Alt");
  await typed.gets("\x1b[<8;1;1M\x1b[<8;1;1m");
});
