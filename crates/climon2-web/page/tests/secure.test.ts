import { expect, test } from "bun:test";
import { secured, styled } from "../src/secure";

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

/** A link to a stylesheet, and what listens to it. */
function link(sheet: object | null) {
  const heard: [string, () => void, unknown][] = [];
  return {
    heard,
    link: {
      sheet,
      addEventListener: (type: string, listener: () => void, options: unknown) =>
        heard.push([type, listener, options]),
    },
  };
}

test("a page whose stylesheet the browser took starts at once", () => {
  const { link: taken, heard } = link({});
  let started = 0;
  styled(taken, () => (started += 1));
  expect(started).toBe(1);
  expect(heard).toEqual([]);
});

test("a page whose stylesheet has not come starts when it has, once", () => {
  const { link: awaited, heard } = link(null);
  let started = 0;
  styled(awaited, () => (started += 1));
  expect(started).toBe(0);
  expect(heard).toHaveLength(1);
  const [type, loaded, options] = heard[0];
  expect(type).toBe("load");
  expect(options).toEqual({ once: true });
  loaded();
  expect(started).toBe(1);
});

test("a page whose stylesheet the browser refused never starts", () => {
  const { link: refused, heard } = link(null);
  let started = 0;
  styled(refused, () => (started += 1));
  // The browser tells of a refused file with another event, which nothing waits for.
  expect(heard.map(([type]) => type)).toEqual(["load"]);
  expect(started).toBe(0);
});

test("a document with no stylesheet never starts", () => {
  let started = 0;
  styled(null, () => (started += 1));
  expect(started).toBe(0);
});
