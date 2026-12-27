import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { keeps, replaced } from "../src/browser-keys";

const file: { bindings: { keymap: string; keys: string[] }[] } = JSON.parse(
  readFileSync(`${import.meta.dir}/key-and-search-cases.json`, "utf8"),
);

test("a key says what it takes the place of in a browser, and on a Mac that is nothing", () => {
  expect([replaced("Ctrl+S", false), replaced("Alt+Left", false), replaced("Ctrl+Shift+Z", false)]).toEqual(["Save page", "Back", "Redo"]);
  expect([replaced("Ctrl+S", true), replaced("X", false), replaced("Alt+Down", false)]).toEqual([undefined, undefined, undefined]);
});

test("each default key with Ctrl and a letter is one that browsers use too", () => {
  const defaults = file.bindings.filter(({ keymap }) => keymap === "default").flatMap(({ keys }) => keys);
  const letters = defaults.filter((key) => /^Ctrl\+[A-Z]$/.test(key));
  expect(letters.length).toBeGreaterThan(5);
  expect(letters.filter((key) => replaced(key, false) === undefined)).toEqual([]);
});

test("the keys that no page is given are named, those of a Mac apart", () => {
  for (const key of ["Ctrl+N", "Ctrl+T", "Ctrl+W", "Ctrl+Tab", "Ctrl+Shift+Tab", "Ctrl+PageUp", "Ctrl+PageDown"]) {
    expect(keeps(false)).toContain(key);
  }
  expect(keeps(true)).toContain("every key with Command");
  expect(keeps(true)).not.toContain("Ctrl+T ");
  expect(keeps(false)).not.toContain("Command");
});

test("the browser's function of every key is the one that its documentation has", () => {
  const functions: Record<string, string[]> = {
    "Go to tab 5": ["Ctrl+5"],
    "Go to tab 6": ["Ctrl+6"],
    "Go to tab 7": ["Ctrl+7"],
    "Select all": ["Ctrl+A"],
    Bookmarks: ["Ctrl+B"],
    "Bookmark this page": ["Ctrl+D"],
    "Search the web": ["Ctrl+E", "Ctrl+K"],
    "Find in page": ["Ctrl+F"],
    "Find next": ["Ctrl+G"],
    "Find previous": ["Ctrl+Shift+G"],
    History: ["Ctrl+H"],
    Downloads: ["Ctrl+J"],
    "Go to the address bar": ["Ctrl+L", "Alt+D"],
    "Open file": ["Ctrl+O"],
    Print: ["Ctrl+P"],
    Reload: ["Ctrl+R"],
    "Reload without the cache": ["Ctrl+Shift+R"],
    "Save page": ["Ctrl+S"],
    Screenshot: ["Ctrl+Shift+S"],
    "View source": ["Ctrl+U"],
    Paste: ["Ctrl+V"],
    "Paste as plain text": ["Ctrl+Shift+V"],
    Cut: ["Ctrl+X"],
    Undo: ["Ctrl+Z"],
    Redo: ["Ctrl+Y", "Ctrl+Shift+Z"],
    "Bookmarks bar": ["Ctrl+Shift+B"],
    "Inspect element": ["Ctrl+Shift+C"],
    "Developer tools": ["Ctrl+Shift+I"],
    Console: ["Ctrl+Shift+J"],
    "Home page": ["Alt+Home"],
    Back: ["Alt+Left"],
    Forward: ["Alt+Right"],
  };
  for (const [does, keys] of Object.entries(functions)) {
    expect([does, ...keys.map((key) => replaced(key, false))]).toEqual([does, ...keys.map(() => does)]);
  }
});
