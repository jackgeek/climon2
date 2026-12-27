// The session that the page draws (#1340): a program writes to its
// terminal, and what the browser shows is compared with cells written here
// by hand. Nothing is read from xterm.js.
import { GROUND, TEXT, cells, choose, drawing, drawn, letter, shows, texts } from "../drawn";
import { Frames } from "../frames";
import { expect, test } from "../harness";
import { Program } from "../program";
import { resizeWindow, settles } from "../room";
import { CLEAR, draws, filled, shown } from "../shown";
import { waitFor } from "../web-monitor";

/** The sixteen colours a program names by number, as the page has them. */
const PALETTE = [
  "rgb(46, 52, 54)",
  "rgb(204, 0, 0)",
  "rgb(78, 154, 6)",
  "rgb(196, 160, 0)",
  "rgb(52, 101, 164)",
  "rgb(117, 80, 123)",
  "rgb(6, 152, 154)",
  "rgb(211, 215, 207)",
  "rgb(85, 87, 83)",
  "rgb(239, 41, 41)",
  "rgb(138, 226, 52)",
  "rgb(252, 233, 79)",
  "rgb(114, 159, 207)",
  "rgb(173, 127, 168)",
  "rgb(52, 226, 226)",
  "rgb(238, 238, 236)",
];

test("WTERM-01: colours and renditions are drawn as the program set them @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const named = (codes: number[]) => codes.map((code) => `\x1b[${code}mx`).join("");
  const range = (from: number) => Array.from({ length: 8 }, (_, at) => from + at);
  const { rows } = await draws(
    page,
    clocks,
    program,
    `${named([...range(30), ...range(90)])}\x1b[0m\r\n` +
      `${named([...range(40), ...range(100)])}\x1b[0m\r\n` +
      "\x1b[38;5;9ma\x1b[38;5;16mb\x1b[38;5;123mc\x1b[38;5;255md\x1b[38;2;1;2;3me\x1b[0m" +
      "\x1b[48;5;232mf\x1b[48;2;250;128;4mg \x1b[0m\r\n" +
      "\x1b[1mbold\x1b[0m \x1b[3mitalic\x1b[0m \x1b[2mdim\x1b[0m \x1b[8mhid\x1b[0m \x1b[7minv\x1b[0m\r\n" +
      "\x1b[4ma\x1b[4:2mb\x1b[4:3mc\x1b[4:4md\x1b[4:5me\x1b[0m\x1b[9mf\x1b[0m\r\n" +
      "\x1b[1;31mred\x1b[0m \x1b[7;32mgreen\x1b[0m",
  );
  expect(filled(rows)).toEqual({
    0: PALETTE.map((colour, column) => ({ column, text: "x", colour })),
    1: PALETTE.map((ground, column) => ({ column, text: "x", ground })),
    2: [
      { column: 0, text: "a", colour: PALETTE[9] },
      { column: 1, text: "b", colour: "rgb(0, 0, 0)" },
      { column: 2, text: "c", colour: "rgb(135, 255, 255)" },
      { column: 3, text: "d", colour: "rgb(238, 238, 238)" },
      { column: 4, text: "e", colour: "rgb(1, 2, 3)" },
      { column: 5, text: "f", ground: "rgb(8, 8, 8)" },
      ...cells(6, "g ", { ground: "rgb(250, 128, 4)" }),
    ],
    3: [
      ...cells(0, "bold", { bold: true }),
      ...cells(5, "italic", { italic: true }),
      ...cells(12, "dim", { colour: "rgba(255, 255, 255, 0.5)" }),
      ...cells(20, "inv", { colour: GROUND, ground: TEXT }),
    ],
    4: [
      { column: 0, text: "a", line: "underline solid" },
      { column: 1, text: "b", line: "underline double" },
      { column: 2, text: "c", line: "underline wavy" },
      { column: 3, text: "d", line: "underline dotted" },
      { column: 4, text: "e", line: "underline dashed" },
      { column: 5, text: "f", line: "line-through solid" },
    ],
    5: [
      ...cells(0, "red", { colour: PALETTE[1], bold: true }),
      ...cells(4, "green", { colour: GROUND, ground: PALETTE[2] }),
    ],
  });
});

test("WTERM-01: wide, combined and right-to-left characters are drawn in their cells @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const { rows } = await draws(
    page,
    clocks,
    program,
    "a界b한c😀d\r\ne\u0301xy\u0915\u094d\r\n\u05e9\u05dc\u05d5\u05dd!\r\n",
  );
  expect(filled(rows)).toEqual({
    0: [
      { column: 0, text: "a" },
      { column: 1, text: "界" },
      { column: 3, text: "b" },
      { column: 4, text: "한" },
      { column: 6, text: "c" },
      { column: 7, text: "😀" },
      { column: 9, text: "d" },
    ],
    1: [
      { column: 0, text: "e\u0301" },
      { column: 1, text: "x" },
      { column: 2, text: "y" },
      // Nothing follows this one: the font may give its mark a width of its
      // own, and a browser then draws what follows beside its cell (README).
      { column: 3, text: "\u0915\u094d" },
    ],
    // Each letter is in the cell the program wrote it to, as in a terminal.
    2: cells(0, "\u05e9\u05dc\u05d5\u05dd!"),
  });
});

test("WTERM-01: the alternate screen and scroll regions are drawn, and the screen before comes back @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const lines = "one\r\ntwo\r\nthree\r\nfour\r\nfive";
  const before = await draws(page, clocks, program, lines);
  const all = { 0: "one", 1: "two", 2: "three", 3: "four", 4: "five" };
  const rows = (of: Record<number, string>) =>
    Object.fromEntries(Object.entries(of).map(([row, text]) => [row, cells(0, text)]));
  expect(filled(before.rows)).toEqual(rows(all));

  // Rows 2 to 4 are a region. A line feed at its end moves them up, a
  // reverse one at its start moves them down, and the rest stays.
  const up = await draws(page, clocks, program, `${lines}\x1b[2;4r\x1b[4;1H\nup\x1b[r`);
  expect(filled(up.rows)).toEqual(rows({ 0: "one", 1: "three", 2: "four", 3: "up", 4: "five" }));
  const down = await draws(page, clocks, program, `${lines}\x1b[2;4r\x1b[2;1H\x1bMdown\x1b[r`);
  expect(filled(down.rows)).toEqual(rows({ 0: "one", 1: "down", 2: "two", 3: "three", 4: "five" }));
  const gone = await draws(page, clocks, program, `${lines}\x1b[2;1H\x1b[M\x1b[2;1H\x1b[2L`);
  expect(filled(gone.rows)).toEqual(rows({ 0: "one", 3: "three", 4: "four", 5: "five" }));

  await program.writes("\x1b[?1049h\x1b[2J\x1b[3;5Halternate");
  const alternate = await shows(page, clocks, "alternate");
  expect(filled(alternate.rows)).toEqual({ 2: cells(4, "alternate") });
  await program.writes("\x1b[?1049l");
  const back = await shows(page, clocks, "three");
  expect(filled(back.rows.slice(0, -1))).toEqual(filled(gone.rows));
});

test("WTERM-01: the cursor is drawn in the shape the program gave it, and where it is @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const shapes = [
    [2, "block", false],
    [1, "block", true],
    [4, "underline", false],
    [3, "underline", true],
    [6, "bar", false],
    [5, "bar", true],
  ] as const;
  for (const [number, shape, blinks] of shapes) {
    const now = await draws(page, clocks, program, `text\x1b[${number} q\x1b[2;4H`);
    expect(now.cursor).toEqual({ row: 1, column: 3, shape, blinks });
    expect(filled(now.rows)).toEqual({ 0: cells(0, "text") });
  }
  const on = await draws(page, clocks, program, "text\x1b[2 q\x1b[1;2H");
  expect(on.cursor).toEqual({ row: 0, column: 1, shape: "block", blinks: false });
  expect(filled(on.rows)).toEqual({ 0: cells(0, "text") });
  const hidden = await draws(page, clocks, program, "text\x1b[?25l");
  expect(hidden.cursor).toBeNull();
  await draws(page, clocks, program, "text\x1b[?25h");
  // Without the keyboard focus it is an outline.
  await page.locator("#sessions button").focus();
  const without = await drawing(clocks, "the outline of a cursor", async () => {
    const { cursor } = await drawn(page);
    return cursor?.shape === "outline" ? cursor : undefined;
  });
  expect(without).toEqual({ row: 0, column: 4, shape: "outline", blinks: false });
});

test("WTERM-01: a window of another size gives the program that size, and is drawn to its edges @all @windows", async ({ page, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const first = await drawn(page);
  await page.setViewportSize({ width: 700, height: 400 });
  const { columns, rows } = await drawing(clocks, "a smaller picture", async () => {
    const now = await drawn(page);
    return now.columns < first.columns && now.rows.length < first.rows.length ? now : undefined;
  });
  // The sidebar takes 250 pixels of the 700, the frame 8 on each side, and 14 are the scroll bar's.
  expect(columns).toBe(Math.floor(420 / (await letter(page))));
  await program.writes(CLEAR);
  await program.writesSize();
  await program.writes(
    `\x1b[1;${columns}HR\x1b[${rows.length};1HL\x1b[${rows.length};${columns}HC`,
  );
  const now = await shows(page, clocks, "R");
  expect(filled(now.rows)).toEqual({
    0: [...cells(0, `SIZE ${rows.length} ${columns}`), { column: columns - 1, text: "R" }],
    [rows.length - 1]: [
      { column: 0, text: "L" },
      { column: columns - 1, text: "C" },
    ],
  });
});

test("WTERM-04: a switch and a resize each show one new picture, and no input goes astray", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const second = await Program.start(web, "Other", used);
  await second.writes(`\x1b[1 q\x1b[3;3Hother`);
  const first = await shown(page, web, clocks, used);
  const old = "\x1b[41mold\x1b[0m ".repeat(200);
  await first.writes(`${CLEAR}${old}\x1b[?1049h\x1b[2J${old}\x1b[5;9r\x1b[?6h\x1b[4 q\x1b[42mfull`);
  await shows(page, clocks, "full");
  await page.keyboard.type("one");
  await first.gets("one");
  // xterm.js draws the next output after a key at once: this is that output.
  await first.writes("echo");
  await shows(page, clocks, "echo");
  const before = await drawn(page);

  // The clocks stand, so what comes of the other session is not painted.
  const count = frames.shows.length;
  await choose(page, "Other");
  await waitFor("the other session to come", async () =>
    frames.latest.bytes.includes("other") ? true : undefined,
  );
  expect(texts(await drawn(page))).toEqual(texts(before));
  await page.keyboard.type("lost");
  const switched = await shows(page, clocks, "other");
  expect(filled(switched.rows)).toEqual({ 2: cells(2, "other") });
  expect(switched.cursor).toEqual({ row: 2, column: 7, shape: "block", blinks: true });
  await page.keyboard.type("two");
  await second.gets("two");
  expect(frames.shows.length).toBe(count + 1);
  expect(frames.latest).toMatchObject({ session: second.session, restoration: count + 1 });

  // The same again for another size, over which the keys are kept.
  await second.writes("+");
  await shows(page, clocks, "other+");
  await resizeWindow(page, 900, 500);
  await settles(page, clocks);
  await waitFor("the session to come at another size", async () =>
    frames.shows.length > count + 1 && frames.latest.bytes.includes("other+") ? true : undefined,
  );
  await page.keyboard.type("three");
  const resized = await drawing(clocks, "a smaller picture", async () => {
    const now = await drawn(page);
    return now.columns < switched.columns && texts(now)[2] === "  other+" ? now : undefined;
  });
  expect(filled(resized.rows)).toEqual({ 2: cells(2, "other+") });
  expect(frames.latest).toMatchObject({
    session: second.session,
    restoration: count + 2,
    columns: resized.columns,
    rows: resized.rows.length,
  });
  await page.keyboard.type("four");
  await second.gets("twothreefour");
  await second.writes(CLEAR);
  await second.writesSize();
  await shows(page, clocks, `SIZE ${resized.rows.length} ${resized.columns}`);

  // Back to the first: it is there as it was, at the size of now, and got nothing else.
  await choose(page, "Fixture");
  await shows(page, clocks, "echo");
  await page.keyboard.type("end");
  await first.gets("oneend");
  await second.gets("twothreefour");
  // Each key said on which picture it was typed, and those were in order.
  const numbers = frames.typed.map(([restoration]) => restoration);
  expect(numbers).toEqual([...numbers].sort((one, other) => one - other));
});

test("WTERM-04: a page that falls behind its session is shown one new picture of it", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await page.keyboard.type("one");
  await program.gets("one");
  const before = await drawn(page);
  const count = frames.shows.length;

  // The clocks stand, so the page draws and acknowledges nothing of far
  // more than may wait for it. The session writes on, and its title comes
  // as state.
  used.sessionText("Flooded");
  await program.runs("yes FALLING-BEHIND | head -n 400000");
  await program.writes(`\x1b]2;Flooded\x07${CLEAR}the end`);
  await expect(page.locator("#sessions")).toContainText("Flooded");
  expect(texts(await drawn(page))).toEqual(texts(before));
  expect(frames.shows.length).toBe(count);
  expect(frames.latest.bytes.length).toBeLessThanOrEqual(2 * 524_288);
  // The page still shows the picture that is past, and what is typed on it
  // reaches the session at once.
  await page.keyboard.type("two");
  await program.gets("onetwo");

  const after = await shows(page, clocks, "the end");
  expect(filled(after.rows)).toEqual({ 0: cells(0, "the end") });
  expect(frames.shows.length).toBe(count + 1);
  await page.keyboard.type("three");
  await program.gets("onetwothree");
});
