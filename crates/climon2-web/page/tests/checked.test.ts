// WMSG-02 of the web monitor acceptance documents, the page's side of it:
// which messages of the web monitor the page takes. Each expectation is
// written from that row and from the web view protocol (Framing, and the
// page of each message). The messages here are those pages' own examples
// and tables, with every field that they name.
import { expect, test } from "bun:test";
import { checked, fits } from "../src/checked";
import { preferences } from "./preferences";

const ROW = {
  session: "0b7c",
  machine: null,
  name: "api",
  title: null,
  command: "cargo watch",
  colour: "bright-blue",
  note: null,
  state: "running",
  letter: "R",
  status: "Running",
  changed: 1797498720123,
  order: 2,
  history: false,
  copy: null,
  delete: "terminate",
  delete_label: "Terminate and remove",
  delete_error: null,
  annotate: null,
};
const BROWSER = {
  id: "5f2c91ab",
  name: "Phone",
  address: "https://box.example",
  paired: 1797498720,
  last_used: 1797498720,
  views: 1,
  since: 1797498720,
  notifications: true,
  notifications_working: true,
  notifications_ended: false,
  hide_names: false,
};
const RELAY = {
  relay: "9f3a",
  name: "desk",
  down: false,
  state: "linked",
  label: "linked",
  version: "0.4.1",
  address: "desk.lan:7222",
  last_linked: "2026-12-24",
  fingerprint: "1a2b-3c4d-5e6f-7a8b",
  paired: "2026-11-27",
  reason: null,
  commands: ["pair", "edit", "disconnect", "forget"],
};
const TEXT_ROW = { text: "one", wrapped: false };
const BOUND = { key: "Ctrl+P", source: "default", warnings: [] };
const COMMAND = {
  id: "palette",
  name: "Command palette",
  group: "Monitor",
  session: null,
  scope: "everywhere",
  source: "default",
  ignored: false,
  keys: [BOUND],
};
const UNAVAILABLE = { id: "exit", reason: "The web monitor does not end from a web view" };
const PASSKEY = { id: "5f2c91ab", name: "Key", added: 1797498720, last_used: null };
const TOAST = {
  id: 1,
  kind: "attention",
  state: null,
  session: "0b7c",
  machine: "box",
  text: "api needs attention",
  detail: null,
  remaining_ms: 3000,
};
const CODE = { state: "code", address: "https://box.example", code: "ABCD2345", expires_ms: 120_000 };
const CHECK = { state: "check", address: "https://box.example", check_number: "123456", suggested_name: "Safari" };

/** One message of each type, with every field. */
const PLAIN: Record<string, unknown>[] = [
  {
    type: "setup",
    browser: "5f2c91ab",
    address: "http://localhost:7280",
    wide_from_px: 700,
    header_items: null,
    strip_items: null,
    show_key_hints: true,
    limits: { clipboard_bytes: 1_048_576 },
    notifications: false,
  },
  { type: "monitor", starting: null, discovery_error: null, attention: 0 },
  { type: "sessions", rows: [ROW], gone: ["0b7d"], complete: true },
  { type: "relays", rows: [RELAY], notice: false },
  { type: "selection", session: null, view: "none", control: null, message: null, older_omitted: false },
  { type: "bindings", prefix: "Ctrl+5", take_control: "T", commands: [COMMAND], notice: null },
  { type: "availability", commands: [UNAVAILABLE] },
  { type: "show", restoration: 1, session: "0b7c", columns: 120, rows: 40 },
  { type: "result", id: 0, error: null },
  // The answer to a `passkey_begin` that was not refused (passkey-begin.md).
  {
    type: "result",
    id: 4,
    error: null,
    challenge: "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA",
    user: "AQIDBAUGBwgJCgsMDQ4PEA",
    exclude: ["-_8"],
  },
  { type: "part_ack", id: 0, number: 0 },
  { type: "part", id: 0, number: 0, rows: [TEXT_ROW], last: true },
  // A part of a clipboard copy (part.md).
  { type: "part", id: 8, number: 1, text: "the end", last: true },
  { type: "input_discarded" },
  { ...preferences() },
  { type: "browsers", browsers: [BROWSER], passkeys: [PASSKEY] },
  { type: "pairing", pairing: null },
  { type: "notice", text: "The pairing ended" },
  { type: "toast", toast: null },
  { type: "bell", toast: 7 },
  { type: "ping" },
  { type: "pong" },
];

const plain = (type: string) => PLAIN.find((message) => message.type === type) as Record<string, unknown>;
const takes = (message: unknown) => checked(JSON.stringify(message)) !== null;

test("wmsg_02: each message of the protocol is taken as it came, with all of its fields", () => {
  for (const message of PLAIN) {
    expect(checked(JSON.stringify(message))).toEqual(message as never);
  }
});

test("wmsg_02: a message that lacks a field, or has one more, is not taken", () => {
  for (const message of PLAIN) {
    expect(takes({ ...message, more: 1 }), `${message.type} more`).toBe(false);
    for (const field of Object.keys(message)) {
      const { [field]: _, ...rest } = message;
      expect(takes(rest), `${message.type} without ${field}`).toBe(false);
      if (field !== "type") {
        // No field of any message is an object without fields.
        expect(takes({ ...message, [field]: {} }), `${message.type} ${field}`).toBe(false);
      }
    }
  }
});

test("wmsg_02: the answer to a notifications_key holds the key as text, and nothing more", () => {
  // notifications-key.md's own example.
  const keyed = {
    type: "result",
    id: 1,
    error: null,
    key: "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs",
  };
  expect(checked(JSON.stringify(keyed))).toEqual(keyed as never);
  expect(takes({ ...keyed, key: "" })).toBe(true);
  for (const key of [null, 1, {}, ["BA"], true]) {
    expect(takes({ ...keyed, key }), JSON.stringify(key)).toBe(false);
  }
  // A refusal has no key, and no key comes with what another answer holds.
  expect(takes({ ...keyed, error: { code: "unavailable", text: "why" } })).toBe(false);
  expect(takes({ ...keyed, more: 1 })).toBe(false);
  expect(takes({ ...keyed, challenge: "AQ", user: "AQ", exclude: [] })).toBe(false);
  expect(takes({ ...keyed, id: -1 })).toBe(false);
  expect(takes({ ...keyed, type: 1 })).toBe(false);
});

test("wmsg_02: a part is of a snapshot or of a clipboard copy, and a copy's is never empty", () => {
  const copy = { type: "part", id: 8, number: 0, text: "…", last: false };
  expect(checked(JSON.stringify(copy))).toEqual(copy as never);
  expect(takes({ ...copy, text: "" })).toBe(false);
  for (const text of [null, 1, ["…"], true]) {
    expect(takes({ ...copy, text }), JSON.stringify(text)).toBe(false);
  }
  // Not both, and neither with what the other holds.
  expect(takes({ ...copy, rows: [] })).toBe(false);
  expect(takes({ ...copy, rows: [TEXT_ROW] })).toBe(false);
  expect(takes({ ...copy, id: -1 })).toBe(false);
  expect(takes({ ...copy, number: -1 })).toBe(false);
  expect(takes({ ...copy, last: 1 })).toBe(false);
  expect(takes({ ...copy, type: 1 })).toBe(false);
});

test("wmsg_02: so is each thing that a message holds", () => {
  const holds: [string, object, (held: unknown) => object][] = [
    ["row", ROW, (held) => ({ ...plain("sessions"), rows: [ROW, held] })],
    ["relay", RELAY, (held) => ({ ...plain("relays"), rows: [RELAY, held] })],
    ["command", COMMAND, (held) => ({ ...plain("bindings"), commands: [COMMAND, held] })],
    ["key", BOUND, (held) => ({ ...plain("bindings"), commands: [{ ...COMMAND, keys: [held] }] })],
    ["unavailable", UNAVAILABLE, (held) => ({ ...plain("availability"), commands: [held] })],
    ["text row", TEXT_ROW, (held) => ({ ...plain("part"), rows: [TEXT_ROW, held] })],
    ["copy", { number: 1, size: 5 }, (held) => ({ ...plain("sessions"), rows: [{ ...ROW, copy: held }] })],
    ["limits", { clipboard_bytes: 1 }, (held) => ({ ...plain("setup"), limits: held })],
    ["starting", { total: 2, ready: 1 }, (held) => ({ ...plain("monitor"), starting: held })],
    ["error", { code: "gone", text: null }, (held) => ({ ...plain("result"), error: held })],
    ["browser", BROWSER, (held) => ({ ...plain("browsers"), browsers: [held] })],
    ["passkey", PASSKEY, (held) => ({ ...plain("browsers"), passkeys: [held] })],
    ["code", CODE, (held) => ({ type: "pairing", pairing: held })],
    ["check", CHECK, (held) => ({ type: "pairing", pairing: held })],
    ["toast", TOAST, (held) => ({ type: "toast", toast: held })],
  ];
  for (const [name, held, around] of holds) {
    expect(takes(around(held)), name).toBe(true);
    expect(takes(around({ ...held, more: 1 })), `${name} more`).toBe(false);
    for (const field of Object.keys(held)) {
      const { [field]: _, ...rest } = held as Record<string, unknown>;
      expect(takes(around(rest)), `${name} without ${field}`).toBe(false);
      expect(takes(around({ ...held, [field]: {} })), `${name} ${field}`).toBe(false);
    }
    for (const other of [[], "text", 1, true]) {
      expect(takes(around(other)), `${name} as ${JSON.stringify(other)}`).toBe(false);
    }
  }
});

test("wmsg_02: a value is taken only within its range", () => {
  const cases: [string, string, unknown[], unknown[]][] = [
    ["show", "restoration", [1, 2 ** 32], [0, -1, 1.5, "1", null]],
    ["show", "columns", [2, 500], [1, 501, 2.5]],
    ["show", "rows", [1, 200], [0, 201]],
    ["show", "session", ["x"], [1, null]],
    ["selection", "view", ["none", "live", "history", "placeholder", "empty", "too_large"], ["dead", null, ""]],
    ["selection", "control", ["controlling", "not_controlling", "acquiring", "restoring", "history", null], ["mine", ""]],
    ["selection", "older_omitted", [true, false], [null, 0]],
    ["selection", "message", ["Reconnecting...", null], [1]],
    ["bindings", "commands", [[]], [null, "palette"]],
    ["bindings", "notice", ["Saved key bindings: not TOML", null], [1]],
    ["availability", "commands", [[]], [null, "exit"]],
    ["monitor", "attention", [0, 9], [-1, 0.5, null, "0"]],
    ["result", "id", [0, Number.MAX_SAFE_INTEGER], [-1, Number.MAX_SAFE_INTEGER + 1, 0.5, null]],
    ["part_ack", "number", [0, 7], [-1, null]],
    ["part", "number", [0, 7], [-1, null]],
    ["part", "rows", [[]], [null, "one"]],
    ["setup", "wide_from_px", [0, 900], [-1, null]],
    ["preferences", "key_mode", ["direct", "prefixed"], ["other", null]],
    ["preferences", "sidebar", ["expanded", "collapsed", "closed"], ["open"]],
    ["preferences", "sidebar_width", [1, 65_535], [0, 65_536]],
    ["preferences", "annotations_height", [1, 65_535], [0, 65_536]],
    ["preferences", "font_size_wide", [6, 40], [5, 41]],
    ["preferences", "font_size_phone", [6, 40], [5, 41]],
    ["preferences", "key_row", [[], ["a", "b"]], [["a", 1], "a", null]],
    ["preferences", "bell", [true], [1, "true", null]],
    ["bell", "toast", [null, 1], [0, "1", true]],
    ["notice", "text", ["", "a"], [1, null]],
  ];
  const browser = (field: string, value: unknown) =>
    takes({ ...plain("browsers"), browsers: [{ ...BROWSER, [field]: value }] });
  for (const field of ["notifications", "notifications_working", "notifications_ended", "hide_names"]) {
    expect([browser(field, true), browser(field, false)], field).toEqual([true, true]);
    expect([browser(field, null), browser(field, 1), browser(field, "true")], field).toEqual([false, false, false]);
  }
  for (const [type, field, good, bad] of cases) {
    for (const value of good) {
      expect(takes({ ...plain(type), [field]: value }), `${type} ${field} ${JSON.stringify(value)}`).toBe(true);
    }
    for (const value of bad) {
      expect(takes({ ...plain(type), [field]: value }), `${type} ${field} ${JSON.stringify(value)}`).toBe(false);
    }
  }
});

test("wmsg_02: the words of a session, a toast and an error are those of their lists, and no other", () => {
  const row = (rest: object) => takes({ ...plain("sessions"), rows: [{ ...ROW, ...rest }] });
  const states =
    "needs_attention acknowledged running idle failed_exit failed_signal succeeded starting awaiting_resources unavailable disconnected link_lost on_hold upgrade link_disconnected dialling terminating removing relay_full pair_again";
  for (const state of states.split(" ")) {
    expect(row({ state }), state).toBe(true);
    expect(takes({ type: "toast", toast: { ...TOAST, kind: "link", state } }), state).toBe(true);
  }
  for (const offer of ["terminate", "remove", "pending"]) {
    expect(row({ delete: offer })).toBe(true);
  }
  expect([row({ state: "asleep" }), row({ delete: "keep" }), row({ changed: -1 }), row({ order: -1 })]).toEqual(
    Array(4).fill(false),
  );
  const bound = (of: object, key: object = {}) =>
    takes({ ...plain("bindings"), commands: [{ ...COMMAND, ...of, keys: [{ ...BOUND, ...key }] }] });
  for (const scope of ["everywhere", "placeholder", "annotations_editor", "links_dialog"]) {
    expect(bound({ scope }), scope).toBe(true);
  }
  for (const session of ["target", "selected", null]) {
    expect(bound({ session }), `${session}`).toBe(true);
  }
  expect(bound({ session: "0b7c" })).toBe(false);
  for (const source of ["default", "settings", "saved", "fixed"]) {
    expect([bound({}, { source }), bound({ source })], source).toEqual([true, true]);
  }
  expect(bound({}, { warnings: ["This key may not reach the web monitor"] })).toBe(true);
  expect(bound({ ignored: true })).toBe(true);
  const wrong = [{ scope: "sidebar" }, { source: "user" }, { ignored: null }, { group: null }].map((of) => bound(of));
  expect([...wrong, bound({}, { source: "user" }), bound({}, { warnings: [1] })]).toEqual(Array(6).fill(false));
  const toast = (kind: string) => takes({ type: "toast", toast: { ...TOAST, kind } });
  for (const kind of "attention failed succeeded copy overflow notice hint announcement link".split(" ")) {
    expect(toast(kind), kind).toBe(true);
  }
  expect(toast("other")).toBe(false);
  expect(takes({ type: "toast", toast: { ...TOAST, kind: "link", state: "asleep" } })).toBe(false);
  expect(takes({ type: "toast", toast: { ...TOAST, id: 0 } })).toBe(false);
  const failed = (code: string) => takes({ type: "result", id: 1, error: { code, text: "why" } });
  const codes =
    "gone unavailable invalid conflict busy not_saved no_room full push_host no_copy ended unreachable not_arrived too_large not_text abandoned";
  for (const code of codes.split(" ")) {
    expect(failed(code), code).toBe(true);
  }
  expect(failed("other")).toBe(false);
  expect(takes({ type: "pairing", pairing: { ...CODE, state: "check" } })).toBe(false);
});

test("wmsg_02: the user's status items are taken as config.toml has them", () => {
  const items = (list: unknown) =>
    ["header_items", "strip_items"].map((field) => takes({ ...plain("setup"), [field]: list }));
  const good = [
    [],
    [{ item: "label" }, { item: "status", width: 200 }, { item: "links", width: "40%" }],
    ["control", "key_mode", "error", "palette_hint"].map((item) => ({ item })),
  ];
  for (const list of good) {
    expect(items(list)).toEqual([true, true]);
  }
  const bad = [[{}], [{ item: "other" }], [{ item: "label", more: 1 }], [{ width: 1 }], ["label"], [null]];
  bad.push([{ item: "label", width: null }], [{ item: "label", width: 0 }], [{ item: "label", rest: true }]);
  for (const list of bad) {
    expect(items(list), JSON.stringify(list)).toEqual([false, false]);
  }
});

test("wmsg_02: what is no JSON object of a known type is not taken", () => {
  for (const data of ["", "{", "{}", "null", "1", '"ping"', "[]", '[{"type":"ping"}]', '{"type":"other"}', '{"type":null}']) {
    expect(checked(data), data).toBeNull();
  }
  // Nor is a type that every object has by its nature.
  for (const type of ["constructor", "toString", "__proto__"]) {
    expect(takes({ type }), type).toBe(false);
  }
});

test("wmsg_02: a message is 65,536 bytes at most, as text and as terminal bytes", () => {
  expect([fits("a".repeat(65_536)), fits("a".repeat(65_537))]).toEqual([true, false]);
  // Bytes count, not characters: each of these is three.
  expect([fits("€".repeat(21_845)), fits("€".repeat(21_846))]).toEqual([true, false]);
  expect([fits(new ArrayBuffer(65_536)), fits(new ArrayBuffer(65_537))]).toEqual([true, false]);
});

test("wmsg_02: a result says whether older history was left out only when it has no error", () => {
  const copied = { type: "result", id: 4, error: null, older_omitted: false };
  for (const older_omitted of [true, false]) {
    expect(takes({ ...copied, older_omitted })).toBe(true);
  }
  for (const wrong of [
    { older_omitted: null },
    { older_omitted: 1 },
    { error: { code: "no_room", text: null } },
    { id: -1 },
    { type: 7 },
    { more: 1 },
    { challenge: "AQ", user: "AQ", exclude: [] },
  ]) {
    expect(takes({ ...copied, ...wrong }), JSON.stringify(wrong)).toBe(false);
  }
});

test("wmsg_02: a result has what a passkey is made with only when it has no error, and all of it as text", () => {
  const begun = PLAIN.find((message) => "challenge" in message) as Record<string, unknown>;
  expect(takes(begun)).toBe(true);
  expect(takes({ ...begun, exclude: [] })).toBe(true);
  expect(takes({ ...begun, error: { code: "full", text: null } })).toBe(false);
  expect(takes({ ...begun, id: -1 })).toBe(false);
  expect(takes({ ...begun, type: 7 })).toBe(false);
  for (const field of ["challenge", "user"]) {
    expect(takes({ ...begun, [field]: null }), field).toBe(false);
    expect(takes({ ...begun, [field]: 1 }), field).toBe(false);
  }
  for (const exclude of [null, "-_8", [1], [null], ["-_8", {}]]) {
    expect(takes({ ...begun, exclude })).toBe(false);
  }
  // And no other message has them.
  expect(takes({ ...plain("part_ack"), challenge: "AQ", user: "AQ", exclude: [] })).toBe(false);
});

test("wlink_04: a relay's state and commands are words of their lists, and its version and reason may be unknown", () => {
  const relay = (rest: object) => takes({ type: "relays", rows: [{ ...RELAY, ...rest }], notice: false });
  for (const state of ["linked", "link_lost", "link_disconnected", "dialling", "pair_again", "relay_full", "upgrade"]) {
    expect(relay({ state }), state).toBe(true);
  }
  expect([relay({ state: "up" }), relay({ state: null }), relay({ state: "" })]).toEqual([false, false, false]);
  const commands = ["pair", "pair_again", "edit", "disconnect", "reconnect", "forget"];
  expect(relay({ commands })).toBe(true);
  expect(relay({ commands: [] })).toBe(true);
  expect([relay({ commands: ["delete"] }), relay({ commands: "edit" }), relay({ commands: [null] })]).toEqual([false, false, false]);
  expect([relay({ version: null }), relay({ reason: null }), relay({ reason: "the relay refused the link; pair again" })]).toEqual([true, true, true]);
  for (const field of ["name", "label", "address", "last_linked", "fingerprint", "paired", "relay"]) {
    expect(relay({ [field]: null }), field).toBe(false);
    expect(relay({ [field]: 1 }), field).toBe(false);
  }
  expect([relay({ version: 1 }), relay({ reason: 1 }), relay({ down: null })]).toEqual([false, false, false]);
});

test("wlink_03: the answer to a relay_pair that paired holds the relay and what it is called, and nothing more", () => {
  // relay-pair.md's own example.
  const linked = {
    type: "result",
    id: 9,
    error: null,
    relay: "9f3a".repeat(16),
    name: "buildbox",
    suggested: "buildbox",
    fingerprint: "1a2b-3c4d-5e6f-7a8b",
    known: false,
  };
  expect(checked(JSON.stringify(linked))).toEqual(linked as never);
  expect(takes({ ...linked, known: true })).toBe(true);
  for (const field of ["relay", "name", "suggested", "fingerprint", "known"]) {
    const { [field]: _, ...rest } = linked as Record<string, unknown>;
    expect(takes(rest), `without ${field}`).toBe(false);
    expect(takes({ ...linked, [field]: null }), field).toBe(false);
    expect(takes({ ...linked, [field]: 1 }), field).toBe(false);
  }
  // A refusal has none of it, and nothing comes with it that another answer holds.
  expect(takes({ ...linked, error: { code: "busy", text: "a pairing is already under way" } })).toBe(false);
  expect(takes({ ...linked, more: 1 })).toBe(false);
  expect(takes({ ...linked, key: "BA" })).toBe(false);
  expect(takes({ ...linked, id: -1 })).toBe(false);
  expect(takes({ ...linked, type: 1 })).toBe(false);
});
