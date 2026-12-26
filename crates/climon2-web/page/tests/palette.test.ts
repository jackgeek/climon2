import { expect, test } from "bun:test";
import type { Command } from "../src/commands";
import { Palette } from "../src/palette";
import { ranked } from "../src/ranking";

const COMMANDS = ["Next", "Quit", "Text"].map(
  (name): Command => ({ id: name.toLowerCase(), name, session: null, scope: "everywhere", keys: [] }),
);

function palette(recent: string[] = []): Palette {
  const palette = new Palette(recent);
  palette.told(COMMANDS);
  return palette;
}
const listed = (palette: Palette) => palette.listed.map(({ command }) => command.id);

test("the first entry is highlighted, and the highlight stops at either end", () => {
  const list = palette();
  const seen = [0, 1, 1, 1, -1, -9].map((by) => {
    list.move(by);
    return list.highlighted?.id;
  });
  expect(seen).toEqual(["next", "quit", "text", "text", "quit", "next"]);
});

test("a changed query lists what it finds and highlights the first", () => {
  const list = palette();
  list.move(2);
  list.search("ext");
  expect([listed(list), list.highlighted?.id]).toEqual([["next", "text"], "next"]);
  list.search("zzz");
  expect([listed(list), list.highlighted]).toEqual([[], undefined]);
  // With no entry there is nothing to move to.
  list.move(1);
  list.search("");
  expect(list.highlighted?.id).toBe("next");
});

test("the highlight stays on its command when the commands are told anew", () => {
  const list = palette();
  list.search("t");
  list.move(1);
  const { highlighted } = list;
  list.told([...COMMANDS].reverse());
  expect(list.highlighted).toBe(highlighted as Command);
  list.told(COMMANDS.filter((command) => command !== highlighted));
  expect(list.highlighted).toBe(list.listed[0].command);
});

test("the commands that were run come first, the latest before the others, and each once", () => {
  const recent: string[] = [];
  const list = palette(recent);
  for (const id of ["quit", "text", "quit"]) {
    list.ran(id);
  }
  expect(recent).toEqual(["quit", "text"]);
  list.search("");
  expect(listed(list)).toEqual(["quit", "text", "next"]);
  // Another palette that has the same list goes on from there.
  expect(listed(palette(recent))).toEqual(["quit", "text", "next"]);
});

test("it lists nothing before it is told a command", () => {
  const list = new Palette([]);
  expect([list.listed, list.highlighted]).toEqual([[], undefined]);
  list.search("");
  expect(list.listed).toEqual([]);
});

test("the highlight goes to a command that is listed, and stays for another", () => {
  const list = palette();
  list.point("text");
  expect(list.highlighted?.id).toBe("text");
  for (const id of ["none", undefined]) {
    list.point(id);
    expect(list.highlighted?.id).toBe("text");
  }
  list.point("next");
  expect(list.highlighted?.id).toBe("next");
});

test("another order of the entries can be given", () => {
  const list = new Palette(["quit"], (query, commands, recent) => ranked(query, [...commands].reverse(), recent));
  list.told(COMMANDS);
  expect(listed(list)).toEqual(["quit", "text", "next"]);
});
