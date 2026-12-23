import { expect, test } from "bun:test";
import { secured } from "../src/secure";

/** What a page opened with `secure` did, in order. */
function opened(secure: boolean | undefined): string[] {
  const did: string[] = [];
  secured({ secure, run: () => did.push("run"), refuse: () => did.push("refuse") });
  return did;
}

test("a page in a secure context runs", () => {
  expect(opened(true)).toEqual(["run"]);
});

test("a page in no secure context refuses, and nothing of it runs", () => {
  expect(opened(false)).toEqual(["refuse"]);
});

test("a page whose browser does not say refuses", () => {
  expect(opened(undefined)).toEqual(["refuse"]);
});
