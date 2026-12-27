// What the page takes of what the web monitor sends (web view protocol,
// Framing): a message of 65,536 bytes at most, which is one JSON object of
// a type that the page knows, with every field of that type, no other, and
// each value within its range. Anything else is a protocol violation, of
// which nothing is used: the page closes the connection with 4007
// (connection.ts) and connects no more (loss.ts).
//
// The page and its web monitor are of one build, so a message that comes to
// have a field, or a value one more word, is changed here with it.
// The compiler asks for each field that messages.ts names. Those that the
// page does not use yet are named here alone.
//
// Two limits. A field that is given twice is not seen: the browser's own
// reader takes the last one. And a text is only seen to be text: whatever
// it says is shown as text and never as markup.
import type { Availability, Begun, Bindings, Bound, Browser, Copied, CopyPart, Invited, Keyed, Linked, Message, Monitor, Passkey, Relay, Row, TextRow, Toast } from "./messages";

/** The most bytes of one message, in either direction. */
const MOST = 65_536;

/** Whether `value` is what a field may hold. */
type Check = (value: unknown) => boolean;

/** What checks each field of a `Holder`, and of those that the page does not use yet. */
type Fields<Holder> = Record<keyof Holder, Check> & Record<string, Check>;

const text: Check = (value) => typeof value === "string";
/** Text that is not empty. */
const words: Check = (value) => text(value) && value !== "";
const flag: Check = (value) => typeof value === "boolean";
const nothing: Check = (value) => value === null;

/** A whole number from `least` to `most`. */
const whole =
  (least: number, most = Number.MAX_SAFE_INTEGER): Check =>
  (value) =>
    Number.isSafeInteger(value) && (value as number) >= least && (value as number) <= most;
const count = whole(0);

/** One of `words`, which are set apart by a space. */
const word = (words: string): Check => {
  const known = words.split(" ");
  return (value) => known.includes(value as string);
};

const either =
  (...checks: Check[]): Check =>
  (value) =>
    checks.some((check) => check(value));
const maybe = (check: Check) => either(nothing, check);
const list =
  (check: Check): Check =>
  (value) =>
    Array.isArray(value) && value.every(check);

/** An object with exactly `fields`. */
const object = <Holder>(fields: Fields<Holder>): Check => {
  const { length } = Object.keys(fields);
  return (value) => {
    const held = Object.entries(value ?? {});
    return held.length === length && held.every(([name, one]) => Object.hasOwn(fields, name) && fields[name](one));
  };
};

/** The status items of the header or of the strip, as `config.toml` has them. */
const item = word("label status control key_mode error links palette_hint");
const items = maybe(list(either(object({ item }), object({ item, width: either(whole(1), text) }))));

/** The state of a session or of a relay's link, of the closed set. */
const state = word(
  "needs_attention acknowledged running idle failed_exit failed_signal succeeded starting awaiting_resources unavailable disconnected link_lost on_hold upgrade link_disconnected dialling terminating removing relay_full pair_again",
);

const row = object<Row>({
  session: text,
  machine: maybe(text),
  name: maybe(text),
  title: maybe(text),
  command: text,
  colour: maybe(text),
  note: maybe(text),
  state,
  letter: maybe(text),
  status: text,
  changed: count,
  order: count,
  history: flag,
  copy: maybe(object({ number: count, size: count })),
  delete: word("terminate remove pending"),
  delete_label: maybe(text),
  delete_error: maybe(text),
  annotate: maybe(text),
});

const relay = object<Relay>({
  relay: text,
  name: text,
  down: flag,
  state: either(word("linked"), state),
  label: text,
  version: maybe(text),
  address: text,
  last_linked: text,
  fingerprint: text,
  paired: text,
  reason: maybe(text),
  commands: list(word("pair pair_again edit disconnect reconnect forget")),
});

const source = word("default settings saved fixed");
const command = object<Bindings["commands"][number]>({
  id: text,
  name: text,
  group: text,
  session: maybe(word("target selected")),
  scope: word("everywhere placeholder annotations_editor links_dialog"),
  source,
  ignored: flag,
  keys: list(object<Bound>({ key: text, source, warnings: list(text) })),
});

const browser = object<Browser>({
  id: text,
  name: text,
  address: text,
  paired: count,
  last_used: count,
  views: count,
  since: maybe(count),
  notifications: flag,
  notifications_working: flag,
  notifications_ended: flag,
  hide_names: flag,
});

const invited = either(
  object<Extract<Invited, { state: "code" }>>({
    state: word("code"),
    address: text,
    code: text,
    expires_ms: count,
  }),
  object<Extract<Invited, { state: "check" }>>({
    state: word("check"),
    address: text,
    check_number: text,
    suggested_name: text,
  }),
);

const toast = object<Toast>({
  id: whole(1),
  kind: word("attention failed succeeded copy overflow notice hint announcement link unconfirmed"),
  state: maybe(state),
  session: maybe(text),
  machine: maybe(text),
  text,
  detail: maybe(text),
  remaining_ms: count,
});

const textRow = object<TextRow>({ text, wrapped: flag });

const refusal = object({
  code: word(
    "gone unavailable invalid conflict busy not_saved no_room full push_host no_copy ended unreachable not_arrived too_large not_text abandoned",
  ),
  text: maybe(text),
});

/** A length on the page and a size of its text, in CSS pixels. */
const pixels = whole(1, 65_535);
const size = whole(6, 40);

/** The fields of the messages of each type, without `type` itself. */
const TYPES: {
  [Type in Message["type"]]: Fields<Omit<Extract<Message, { type: Type }>, "type">>;
} = {
  setup: {
    browser: text,
    address: text,
    wide_from_px: count,
    header_items: items,
    strip_items: items,
    show_key_hints: flag,
    limits: object({ clipboard_bytes: count }),
    notifications: flag,
  },
  monitor: {
    starting: maybe(object<NonNullable<Monitor["starting"]>>({ total: count, ready: count })),
    discovery_error: maybe(text),
    attention: count,
  },
  sessions: { rows: list(row), gone: list(text), complete: flag },
  relays: { rows: list(relay), notice: flag },
  selection: {
    session: maybe(text),
    view: word("none live history placeholder empty too_large"),
    control: maybe(word("controlling not_controlling acquiring restoring history")),
    message: maybe(text),
    older_omitted: flag,
  },
  bindings: { prefix: text, take_control: text, commands: list(command), notice: maybe(text) },
  availability: { commands: list(object<Availability["commands"][number]>({ id: text, reason: text })) },
  show: { restoration: whole(1), session: text, columns: whole(2, 500), rows: whole(1, 200) },
  // The answers to a `passkey_begin`, a `snapshot_take`, a `notifications_key`
  // and a `relay_pair` have fields of their own: `BEGUN`, `COPIED`, `KEYED`
  // and `LINKED`. So has a part of a clipboard copy: `COPY_PART`.
  result: { id: count, error: maybe(refusal) },
  part_ack: { id: count, number: count },
  part: { id: count, number: count, rows: list(textRow), last: flag },
  input_discarded: {},
  preferences: {
    key_mode: word("direct prefixed"),
    sidebar: word("expanded collapsed closed"),
    sidebar_width: pixels,
    annotations_height: pixels,
    drawers_hidden: flag,
    font_size_wide: size,
    font_size_phone: size,
    key_row: list(text),
    bell: flag,
    first_run_hint_shown: flag,
    strip_decorations: flag,
    screen_reader_mode: flag,
    minimum_contrast: flag,
    phone_zoom: flag,
  },
  browsers: {
    browsers: list(browser),
    passkeys: list(object<Passkey>({ id: text, name: text, added: count, last_used: nothing })),
  },
  pairing: { pairing: maybe(invited) },
  notice: { text },
  toast: { toast: maybe(toast) },
  bell: { toast: maybe(whole(1)) },
  ping: {},
  pong: {},
};

/** The answer to a `passkey_begin` that was not refused, whole. */
const BEGUN = object<Begun>({
  type: text,
  id: count,
  error: nothing,
  challenge: text,
  user: text,
  exclude: list(text),
});

/** The answer to a `snapshot_take` that was done, whole. */
const COPIED = object<Copied>({ type: text, id: count, error: nothing, older_omitted: flag });

/** The answer to a `notifications_key` that was not refused, whole. */
const KEYED = object<Keyed>({ type: text, id: count, error: nothing, key: text });

/** The answer to a `relay_pair` that paired, whole. */
const LINKED = object<Linked>({
  type: text,
  id: count,
  error: nothing,
  relay: text,
  name: text,
  suggested: text,
  fingerprint: text,
  known: flag,
});

/** A part of a clipboard copy, whole: it has text where a snapshot's has rows. */
const COPY_PART = object<CopyPart>({ type: text, id: count, number: count, text: words, last: flag });

/** What checks a message of each type whole. */
const MESSAGES = new Map(
  Object.entries(TYPES).map(([type, fields]) => [type, object({ ...fields, type: text })]),
);
MESSAGES.set("part", either(MESSAGES.get("part") as Check, COPY_PART));
MESSAGES.set("result", either(MESSAGES.get("result") as Check, BEGUN, COPIED, KEYED, LINKED));

/** Whether `data`, a text message or terminal bytes, is no longer than a message may be. */
export function fits(data: string | ArrayBuffer): boolean {
  const { byteLength } = typeof data === "string" ? new TextEncoder().encode(data) : data;
  return byteLength <= MOST;
}

/** The message that the text `data` holds, or null when the protocol allows no such message. */
export function checked(data: string): Message | null {
  try {
    const message = JSON.parse(data);
    // A type that nothing checks throws, as what is no JSON does.
    return (MESSAGES.get(message.type) as Check)(message) ? message : null;
  } catch {
    return null;
  }
}
