import { expect, test } from "bun:test";
import { Requests } from "../src/requests";

test("each request has a number above the last one's, whatever it asks for", () => {
  const sent: unknown[] = [];
  const requests = new Requests((message) => sent.push(JSON.parse(message)));
  expect(requests.make("session_select", { session: "b/a" })).toBe(1);
  expect(requests.make("preference_set", { name: "sidebar", value: "closed" })).toBe(2);
  // One that is sent elsewhere has its number of the same row.
  expect(requests.number()).toBe(3);
  expect(requests.make("preference_set", { name: "sidebar", value: "open" })).toBe(4);
  expect(sent).toEqual([
    { type: "session_select", id: 1, session: "b/a" },
    { type: "preference_set", id: 2, name: "sidebar", value: "closed" },
    { type: "preference_set", id: 4, name: "sidebar", value: "open" },
  ]);
});
