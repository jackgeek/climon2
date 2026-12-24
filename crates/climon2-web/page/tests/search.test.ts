// WUI-06 of the web monitor acceptance documents at Contract, its sessions
// half: the page's search against the case file that the monitor library
// generates (crates/climon2-monitor/tests/cases.rs), which is a link here.
// The cases below it are the page's own: what a user does in the field.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { LIMIT, Query, matches, text } from "../src/search";
import { row } from "./row";

type Cases = {
  rows: { status: string; machine: string | null; name: string | null; label: string; text: string }[];
  search: { query: string; matches: number[] }[];
  pasted: { pasted: string; limit: number; query: string }[];
};

const cases: Cases = JSON.parse(
  readFileSync(`${import.meta.dir}/key-and-search-cases.json`, "utf8"),
);

/** A search field, as far as the page uses it, with `value` and what is selected in it. */
function field(value = "", start = value.length, end = start) {
  return {
    value,
    selectionStart: start,
    selectionEnd: end,
    setSelectionRange(start: number, end: number) {
      this.selectionStart = start;
      this.selectionEnd = end;
    },
  };
}

/** The rows of the case file, as the web monitor tells them. */
const rows = cases.rows.map(({ status, machine, name, label }, at) =>
  row(`${at}`, { status, machine, name, title: label }),
);

test("a row is searched by the text that the library makes of it", () => {
  expect(rows.length).toBeGreaterThan(0);
  expect(rows.map(text)).toEqual(cases.rows.map((row) => row.text));
  // A session that has no title is searched by its command, as it is called.
  expect(text(row("1", { command: "cargo watch" }))).toBe("Idle cargo watch");
});

test("every query finds the rows that the library finds, in their order", () => {
  expect(cases.search.length).toBeGreaterThan(0);
  for (const { query, matches: found } of cases.search) {
    const listed = rows.flatMap((row, at) => (matches(query, text(row)) ? [at] : []));
    expect(listed, JSON.stringify(query)).toEqual(found);
  }
});

test("a paste is what the library makes of it", () => {
  expect(cases.pasted.length).toBeGreaterThan(0);
  for (const { pasted, limit, query } of cases.pasted) {
    const mine = new Query(field(), limit);
    mine.pastes(pasted);
    expect(mine.text, JSON.stringify(pasted)).toBe(query);
    expect(mine.refused).toBe(query === "");
  }
});

test("a paste takes the place of what is selected, and the cursor goes behind it", () => {
  const input = field("api build now", 4, 9);
  const query = new Query(input);
  query.pastes("a\r\nb\u0085");
  expect(input).toMatchObject({ value: "api a b now", selectionStart: 7, selectionEnd: 7 });
  expect(query.text).toBe("api a b now");
});

test("an edit past the limit is refused whole, and one that fits says so no more", () => {
  const input = field("été");
  const query = new Query(input, 5);
  query.changed();
  expect([query.text, query.refused]).toEqual(["été", false]);
  // Five bytes fit and six do not: bytes count, and not characters.
  Object.assign(input, field("étéx", 1));
  query.changed();
  expect([query.text, query.refused]).toEqual(["été", true]);
  Object.assign(input, field("abcdété", 4));
  query.changed();
  // What was typed is gone, and the cursor is where it was before.
  expect(input).toMatchObject({ value: "été", selectionStart: 0, selectionEnd: 0 });
  query.pastes("xy");
  expect([query.text, query.refused]).toEqual(["été", true]);
  Object.assign(input, field("ét"));
  query.changed();
  expect([query.text, query.refused]).toEqual(["ét", false]);
  query.pastes("xyz");
  expect([query.text, query.refused]).toEqual(["ét", true]);
  query.pastes("x");
  expect([query.text, query.refused]).toEqual(["étx", false]);
  // A refused edit after a paste leaves the paste.
  input.value = "étxxx";
  query.changed();
  expect(input.value).toBe("étx");
});

test("an edit that fits is left as the browser made it, with what is selected", () => {
  const input = field("api", 0, 3);
  const query = new Query(input);
  expect([query.text, query.refused]).toEqual(["", false]);
  query.changed();
  expect(query.text).toBe("api");
  expect(input).toMatchObject({ value: "api", selectionStart: 0, selectionEnd: 3 });
});

test("a search that is cleared holds nothing", () => {
  const input = field();
  const query = new Query(input, 3);
  query.pastes("api");
  query.pastes("x");
  query.clear();
  expect([input.value, query.text, query.refused]).toEqual(["", "", false]);
  input.value = "long";
  query.changed();
  expect(input.value).toBe("");
});

test("a search holds as much as the monitor's does by default", () => {
  const query = new Query(field());
  query.pastes("x".repeat(LIMIT));
  expect(query.text).toHaveLength(4096);
  query.pastes("x");
  expect(query.refused).toBe(true);
  expect(query.text).toHaveLength(4096);
});
