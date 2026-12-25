import { expect, test } from "bun:test";
import type { Row } from "../src/messages";
import { Rows, columns, full, label, lines } from "../src/rows";
import { row } from "./row";

// It begins below any digit of a session ID here: this machine is first even so.
const RELAY = "0a".repeat(32);

/** The sessions that `rows` lists, in order. */
function listed(rows: Rows): string[] {
  return rows.listed().map((row) => row.session);
}

function told(rows: Row[], gone: string[] = []) {
  return { type: "sessions" as const, rows, gone, complete: true };
}

test("rows are in the monitor's order: group, newest change, session ID, machine", () => {
  const expected = [
    row("9", { order: 0, changed: 1 }),
    row("8", { order: 2, changed: 9 }),
    row("7", { order: 2, changed: 8 }),
    row("1", { order: 6 }),
    row(`${RELAY}/1`, { order: 6 }),
    row(`cd${RELAY}/1`, { order: 6 }),
    row(`${RELAY}/2`, { order: 6 }),
    row("3", { order: 6 }),
    row("4", { order: 6 }),
  ];
  const sessions = expected.map((row) => row.session);
  for (const sent of [expected, [...expected].reverse()]) {
    const rows = new Rows();
    rows.take(told(sent));
    expect(listed(rows)).toEqual(sessions);
  }
});

test("a message changes the rows it names and leaves the others", () => {
  const rows = new Rows();
  expect(rows.listed()).toEqual([]);
  rows.take(told([row("1"), row("2"), row("3")]));
  rows.take(told([row("3", { order: 0 }), row("4")], ["1"]));
  expect(rows.listed()).toEqual([row("3", { order: 0 }), row("2"), row("4")]);
});

test("a row is called by its name, else its title, else its command", () => {
  expect(label(row("1", { name: "api", title: "Build" }))).toBe("api");
  expect(label(row("1", { title: "Build" }))).toBe("Build");
  expect(label(row("1"))).toBe("bash");
});

test("in full it is its name and its title, or the one it has", () => {
  expect(full(row("1", { name: "api", title: "Build" }))).toBe("api • Build");
  expect(full(row("1", { name: "api" }))).toBe("api");
  expect(full(row("1", { title: "Build" }))).toBe("Build");
  expect(full(row("1"))).toBe("bash");
});

test("in the sidebar a row is two lines: what it is called and its status, its title and its machine", () => {
  const session = { status: "Running", command: "cargo watch" };
  const shown = (rest: Partial<Row>) =>
    lines(row("1", { ...session, ...rest })).map((line) => line.map(({ kind, text }) => [kind, text]));
  expect(shown({ name: "api", title: "vim", machine: "laptop" })).toEqual([
    [["name", "api"], ["status", "Running"]],
    [["title", "vim"], ["machine", "laptop"]],
  ]);
  // What is its label is not said twice.
  expect(shown({ title: "vim" })).toEqual([
    [["name", "vim"], ["status", "Running"]],
    [["title", ""], ["machine", ""]],
  ]);
  expect(shown({ name: "api" })[1][0]).toEqual(["title", "cargo watch"]);
});

test("in the large list a row is one line of four columns", () => {
  const shown = (rest: Partial<Row>) =>
    columns(row("1", rest)).map((line) => line.map(({ kind, text }) => [kind, text]));
  expect(shown({ name: "api", title: "vim", machine: "laptop" })).toEqual([
    [["name", "api"], ["title", "vim"], ["machine", "laptop"], ["status", "Idle"]],
  ]);
  expect(shown({})).toEqual([[["name", ""], ["title", "bash"], ["machine", ""], ["status", "Idle"]]]);
});

test("#2211: what is wrong with a session takes the place of its title, on the second of the two lines", () => {
  const session = row("1", { name: "api", title: "vim", status: "Idle", machine: "laptop" });
  const [first, second] = lines(session, "Connection lost");
  expect(first).toEqual(lines(session)[0]);
  expect(second).toEqual([
    { kind: "error", text: "Connection lost" },
    { kind: "machine", text: "laptop" },
  ]);
  expect(lines(session, null)).toEqual(lines(session));
});
