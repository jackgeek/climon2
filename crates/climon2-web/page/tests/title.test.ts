// WUI-14 of the web monitor acceptance documents, in the page's logic: what
// the page's title is. Each expectation is written from that row and from the
// owner's decision on #1455.
import { expect, test } from "bun:test";
import { title } from "../src/title";

test("WUI-14: the title counts the sessions that need attention, while any does", () => {
  expect([0, 1, 2, 12].map(title)).toEqual(["🔗 climon2", "🔗 climon2 (1)", "🔗 climon2 (2)", "🔗 climon2 (12)"]);
});
