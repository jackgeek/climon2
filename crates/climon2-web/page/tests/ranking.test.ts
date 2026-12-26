// WUI-06 of the web monitor acceptance documents at Contract, its palette
// half: the page's order of the commands against the case file that the
// monitor library generates (crates/climon2-monitor/tests/cases.rs), which is
// a link here.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { grouped, matched, ranked } from "../src/ranking";

type Cases = {
  commands: { id: string; name: string }[];
  ranking: { query: string; recent: string[]; ranked: { id: string; letters: number[] }[] }[];
};

const cases: Cases = JSON.parse(readFileSync(`${import.meta.dir}/key-and-search-cases.json`, "utf8"));

/** How close `query` is to `text`. */
const score = (query: string, text: string) => matched(query, text)?.score;

test("WUI-06: every query lists the commands that the library lists, in its order and with its letters", () => {
  expect(cases.ranking.length).toBeGreaterThan(0);
  for (const { query, recent, ranked: listed } of cases.ranking) {
    const mine = ranked(query, cases.commands, recent).map(({ command, letters }) => ({ id: command.id, letters }));
    expect(mine as object[], JSON.stringify([query, recent])).toEqual(listed);
  }
});

test("a name has only the characters whose rules the page has", () => {
  for (const { name } of cases.commands) {
    expect(name).toMatch(/^[A-Za-z ]+$/);
  }
});

test("a letter counts more at the start of a word, most at the start of all, and right after another one", () => {
  expect([score("a", "abc"), score("a", "b abc"), score("a", "bac")]).toEqual([32, 24, 16]);
  expect(score("ab", "abc")).toBe(32 + 20);
  // A gap costs 3, and 1 for each letter in it.
  expect(score("ac", "abc")).toBe(32 + 16 - 4);
  expect(score("ad", "abcd")).toBe(32 + 16 - 5);
  expect(score("ab", "a b")).toBe(32 + 24 - 4);
});

test("the closest way to find a query is taken, and the last of those as close", () => {
  expect(matched("se", "xsxexse")?.letters).toEqual([5, 6]);
  expect(matched("b", "abab")?.letters).toEqual([3]);
  expect(matched("B", "AB")?.letters).toEqual([1]);
});

test("a query that is not there in its order is not found", () => {
  expect([matched("ba", "ab"), matched("abc", "ab"), matched("a", "")]).toEqual([undefined, undefined, undefined]);
  expect(matched("", "ab")).toEqual({ score: 0, letters: [] });
});

test("with a query the commands that were run do not come first", () => {
  const commands = ["one", "two"].map((id) => ({ id, name: "Same name" }));
  const order = (query: string) => ranked(query, commands, ["two"]).map(({ command }) => command.id);
  expect([order(""), order("same")]).toEqual([["two", "one"], ["one", "two"]]);
});

test("the entries of a group are together, the best first, and the groups in the order of the commands", () => {
  const commands = [["Open list", "One"], ["Next list", "Two"], ["List", "One"], ["Quit", "Two"]].map(([name, group]) => ({ id: name, name, group }));
  const names = (query: string) => grouped(query, commands, []).map(({ command }) => command.name);
  expect(names("")).toEqual(["Open list", "List", "Next list", "Quit"]);
  expect(names("list")).toEqual(["List", "Open list", "Next list"]);
  expect(names("nextlist")).toEqual(["Next list"]);
  expect(grouped("list", commands, [])[0].letters).toEqual([0, 1, 2, 3]);
});
