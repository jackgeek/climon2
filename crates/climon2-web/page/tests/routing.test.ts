// WKEY-01 of the web monitor acceptance documents at Contract: the page's
// key routing against the case file that the monitor library generates
// (crates/climon2-monitor/tests/cases.rs), which is a link here.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import type { Bindings } from "../src/messages";
import { Keymap, type Mode, type Resolved, Routing } from "../src/routing";

type Gives = "wait" | { run: string } | { send: string[] };
type Step =
  | { press: string; gives: Gives }
  | { paste: true; gives: Gives }
  | { change: "target" | "control" }
  | { send_next: true };
type Cases = {
  keymaps: { name: string; prefix: string }[];
  bindings: { keymap: string; id: string; scope: Bindings["commands"][number]["scope"]; keys: string[] }[];
  routing: { keymap: string; mode: Mode; steps: Step[] }[];
};

const cases: Cases = JSON.parse(readFileSync(`${import.meta.dir}/key-and-search-cases.json`, "utf8"));

/** The keymap `name` of the file, as the web monitor tells it. */
function keymap(name: string): Keymap {
  const { prefix } = cases.keymaps.find((one) => one.name === name) as { prefix: string };
  const commands = cases.bindings
    .filter((one) => one.keymap === name)
    .map(({ id, scope, keys }) => ({
      id,
      name: id,
      group: "Monitor",
      source: "default" as const,
      ignored: false,
      session: null,
      scope,
      keys: keys.map((key) => ({ key, source: "default" as const, warnings: [] })),
    }));
  return new Keymap({ prefix, commands });
}

/** `resolved` for the key `key`, as the file writes it. */
function gives(resolved: Resolved, key: string, prefix: string): Gives {
  if (resolved === "send") {
    return { send: [key] };
  }
  return resolved === "send_prefixed" ? { send: [prefix, key] } : resolved;
}

/** What `step` gives, if it gives something. */
function taken(routing: Routing, step: Step, prefix: string): Gives | undefined {
  if ("press" in step) {
    return gives(routing.press(step.press), step.press, prefix);
  }
  if ("paste" in step) {
    return { send: routing.paste() ? [prefix] : [] };
  }
  if ("change" in step) {
    routing.retarget();
  } else {
    routing.sendNext();
  }
  return undefined;
}

test("WKEY-01: the page does what the library says for every case", () => {
  expect(cases.routing.length).toBeGreaterThan(700);
  for (const { keymap: name, mode, steps } of cases.routing) {
    const keys = keymap(name);
    const routing = new Routing(keys, mode);
    for (const [at, step] of steps.entries()) {
      const expected = "gives" in step ? step.gives : undefined;
      const said = JSON.stringify({ name, mode, steps, at });
      expect([said, taken(routing, step, keys.prefix)]).toEqual([said, expected]);
    }
  }
});

test("a key that acts inside one element is that element's alone", () => {
  const keys = keymap("default");
  const locals = cases.bindings.filter(({ keymap, scope }) => keymap === "default" && scope !== "everywhere");
  expect(locals.length).toBeGreaterThan(3);
  for (const { id, scope, keys: own } of locals) {
    for (const key of own) {
      expect(keys.command(scope, key)).toBe(id);
      expect(keys.command("everywhere", key)).not.toBe(id);
    }
  }
});

test("a key that the library has no name for is no command's", () => {
  const routing = new Routing(keymap("default"), "direct");
  expect(routing.press(undefined)).toBe("send");
  routing.press("Ctrl+5");
  expect(routing.press(undefined)).toBe("send_prefixed");
});

test("another key mode and another table hold from the next key on, and a prefix goes on waiting", () => {
  const routing = new Routing(keymap("default"), "direct");
  routing.press("Ctrl+5");
  routing.switch("prefixed");
  expect(routing.pending).toBe(true);
  expect(routing.press("Ctrl+P")).toEqual({ run: "palette" });
  expect(routing.press("Ctrl+P")).toBe("send");
  routing.press("Ctrl+5");
  routing.rebind(keymap("saved"));
  expect(routing.press("Ctrl+O")).toEqual({ run: "palette" });
});
