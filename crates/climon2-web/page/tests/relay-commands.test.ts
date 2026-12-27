// What a relay command does that is chosen in the palette (WLINK-06 of the
// web monitor acceptance documents; links-dialog.md of the terminal monitor,
// "From the palette"): which commands those are, and where the keyboard is
// as the links dialog opens for one.
import { expect, test } from "bun:test";
import { RELAY, chosen, focused } from "../src/relay-commands";

test("the five relay commands of the monitor library are the dialog's, and Monitor links is none", () => {
  expect(RELAY).toEqual({
    "links.pair": "pair",
    "links.edit": "edit",
    "links.disconnect": "disconnect",
    "links.reconnect": "reconnect",
    "links.forget": "forget",
  });
  expect(RELAY["links.open"]).toBeUndefined();
});

test("each relay command opens the dialog for itself when it is chosen, and does nothing before", () => {
  const opened: string[] = [];
  const does = chosen((command) => opened.push(command));
  expect(Object.keys(does)).toEqual(Object.keys(RELAY));
  expect(opened).toEqual([]);
  does["links.forget"]();
  does["links.pair"]();
  expect(opened).toEqual(["forget", "pair"]);
});

test("the keyboard is on the command's button where it applies to the highlighted relay", () => {
  const applies = ["pair", "edit", "disconnect", "forget"] as const;
  expect(focused("edit", applies, false)).toBe("edit");
  expect(focused("disconnect", applies, false)).toBe("disconnect");
  expect(focused("forget", applies, false)).toBe("forget");
});

test("it is on Close where the command does not apply, where no relay is remembered, and while the connection is lost", () => {
  expect(focused("reconnect", ["pair", "edit", "disconnect", "forget"], false)).toBeUndefined();
  expect(focused("edit", undefined, false)).toBeUndefined();
  expect(focused("edit", [], false)).toBeUndefined();
  expect(focused("edit", ["edit"], true)).toBeUndefined();
});

test("Pair has a form and no button of a relay, also where the relay can be paired with again", () => {
  expect(focused("pair", ["pair", "pair_again", "edit"], false)).toBeUndefined();
  expect(focused("pair", undefined, false)).toBeUndefined();
});
