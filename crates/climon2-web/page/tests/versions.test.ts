import { expect, test } from "bun:test";
import { type Held, Versions } from "../src/versions";

/** A tab whose session storage outlives its pages, and what they did, in order. */
class Tab {
  readonly kept = new Map<string, string>();
  readonly did: string[] = [];
  /** Whether the browser lets the page read its session storage, and write it. */
  reads = true;
  writes = true;
  /** The session that the page showed last, and what its user typed and has not inserted or saved. */
  session: string | null = null;
  held: Held[] = [];

  /** The page's versions, as the script makes them when it starts. */
  load(): Versions {
    return new Versions({
      storage: () => {
        const allowed = (does: boolean) => {
          if (!does) {
            throw new Error("SecurityError");
          }
        };
        return {
          getItem: (name) => {
            allowed(this.reads);
            return this.kept.get(name) ?? null;
          },
          setItem: (name, value) => {
            allowed(this.writes);
            this.kept.set(name, value);
          },
          removeItem: (name) => void this.kept.delete(name),
        };
      },
      reload: () => this.did.push("reload"),
      stop: () => this.did.push("stop"),
      session: () => this.session,
      held: () => this.held,
      waits: (held) => this.did.push(`waits ${held.map(({ name, text }) => `${name}: ${text}`)}`),
    });
  }
}

test("a page that is out of date reloads itself once, and then stops", () => {
  const tab = new Tab();
  tab.load().differ();
  expect(tab.did).toEqual(["reload"]);
  expect([...tab.kept]).toEqual([["reloaded", ""]]);

  // The next page reads the marker and deletes it at once.
  const next = tab.load();
  expect(tab.kept.size).toBe(0);
  next.differ();
  expect(tab.did).toEqual(["reload", "stop"]);
  expect(tab.kept.size).toBe(0);
  next.differ();
  expect(tab.did).toEqual(["reload", "stop", "stop"]);

  // The user's own Reload is a new start.
  tab.load().differ();
  expect(tab.did).toEqual(["reload", "stop", "stop", "reload"]);
});

test("a page that the web monitor took reloads itself at the next upgrade", () => {
  const tab = new Tab();
  tab.load().differ();
  const next = tab.load();
  next.match();
  next.differ();
  expect(tab.did).toEqual(["reload", "reload"]);
});

test("WLOSS-11: the marker holds the session that the page showed last, by which the next page has it back, once", () => {
  const tab = new Tab();
  const opened = tab.load();
  // Its user opened it: it comes back to nothing.
  expect(opened.resumed).toBeNull();
  opened.match();
  tab.session = "a";
  opened.differ();
  expect([...tab.kept]).toEqual([["reloaded", "a"]]);
  expect(tab.load().resumed).toEqual({ session: "a" });
  expect(tab.kept.size).toBe(0);
  expect(tab.load().resumed).toBeNull();
});

test("WLOSS-11: a page that showed no session comes back by itself too, to none", () => {
  const tab = new Tab();
  tab.load().differ();
  expect(tab.load().resumed).toEqual({ session: null });
});

test("WLOSS-11: a page that holds the user's text does not reload, and leaves no marker", () => {
  const tab = new Tab();
  const held = [
    { name: "Text to insert", text: "draft" },
    { name: "Note", text: "" },
  ];
  tab.held = held;
  tab.load().differ();
  expect(tab.did).toEqual(["waits Text to insert: draft,Note: "]);
  expect(tab.kept.size).toBe(0);
  // Nor does it stop, which would discard the text, where it could not reload.
  tab.writes = false;
  tab.load().differ();
  tab.reads = false;
  tab.load().differ();
  expect(tab.did).toEqual(Array(3).fill("waits Text to insert: draft,Note: "));
});

test("a page that cannot read or leave the marker does not reload itself", () => {
  for (const [reads, writes] of [
    [true, false],
    [false, true],
    [false, false],
  ]) {
    const tab = new Tab();
    tab.reads = reads;
    tab.writes = writes;
    const versions = tab.load();
    versions.differ();
    expect(tab.did).toEqual(["stop"]);
    // It cannot tell that it reloaded, so its user opened it.
    expect(versions.resumed).toBeNull();
  }
});

/** An answer with `status`, and the object `{"result":"waiting"}`. */
const answer = (status: number) => ({ status, json: async () => ({ result: "waiting" }) });

test("an answer of 409 says that the page is out of date", async () => {
  const tab = new Tab();
  expect(await tab.load().read(answer(409))).toBeNull();
  expect(tab.did).toEqual(["reload"]);
});

test("an answer of 200 is its object, and says that the page is up to date", async () => {
  const tab = new Tab();
  tab.load().differ();
  const next = tab.load();
  expect(await next.read(answer(200))).toEqual({ result: "waiting" });
  next.differ();
  expect(tab.did).toEqual(["reload", "reload"]);
});

test("any other answer has no object, and says nothing of the page's build", async () => {
  for (const status of [400, 403, 404, 413, 421, 431, 500]) {
    const tab = new Tab();
    tab.load().differ();
    const next = tab.load();
    expect(await next.read(answer(status))).toEqual({});
    expect(tab.did).toEqual(["reload"]);
    next.differ();
    expect(tab.did).toEqual(["reload", "stop"]);
  }
});
