// The commands of the web view: those of the monitor library, which the web
// monitor tells with their keys (`bindings`), and the web view's own. Which
// of them can run now, on which session, and why the others cannot. What each
// does is the view's (`commands` of view.ts).
//
// A command that a later ticket builds is in `LATER`, and says so. The ticket
// takes it from there and gives it something to do in the view.
import type { Bindings } from "./messages";
import { type Mode, alone } from "./routing";

export type Command = Pick<Bindings["commands"][number], "id" | "name" | "session" | "scope" | "keys">;

/** What the palette says of a command that is not built yet. */
const NOT_YET = "Not in the web view yet";
/** What it says of one of the wide layout, as the phone layout has no drawers. */
const WIDE_ONLY = "Only in the wide layout";
/** The monitor library's words, for a session that the web monitor does not speak of. */
const NO_SESSION = "No session selected";
const NO_SCREEN = "Only on the take control screen";
const EDITOR_ONLY = "Only in the annotations editor";
/** What it says of the two commands that write the device's clipboard where the browser gives the page no way to, and of Copy session clipboard while nothing can be fetched. */
const NO_CLIPBOARD = "This browser has no clipboard function";
const NOT_CONNECTED = "Not connected";
/** What it says of Copy selection with nothing to copy, in the library's words. */
const NO_TEXT = "No text selected";

/** The web view's own commands. They have no key, and no other monitor has them. */
const OWN = [
  ["web.compose", "Compose"],
  ["web.copy", "Select and copy"],
  ["web.font_smaller", "Smaller font"],
  ["web.font_larger", "Larger font"],
  ["web.screen_reader", "Toggle screen reader mode"],
  ["web.settings", "Settings"],
].map(([id, name]): Command => ({ id, name, session: null, scope: "everywhere", keys: [] }));

/** The commands that are not built yet, by the ticket that builds them. */
const LATER = new Set([
  // #1401
  "bell.toggle",
]);

/** Every command of the web view, in the order of the palette: the library's of `bindings`, and then its own. */
export function commands(bindings: { commands: readonly Command[] } | undefined): Command[] {
  return [...(bindings?.commands ?? []), ...OWN];
}

/**
 * What a command is run on, kept from when it was asked for: the `target`,
 * which is the session of the highlighted row where a list of sessions had
 * the keyboard and else the selected one, and the session that was
 * `selected`.
 */
export type Aim = Record<"target" | "selected", string | null>;

/** How the web view stands now. */
export type Now = {
  /** Why each command that cannot run for the selected session cannot, as the web monitor says. */
  told: ReadonlyMap<string, string>;
  selected: string | null;
  /** Whether `session` is there. */
  listed(session: string | null): boolean;
  wide: boolean;
  /** Whether the session's text can be `by` pixels larger, or smaller if negative. */
  enlarges(by: number): boolean;
  /** Whether the annotations drawer, or the sheet that it is on a phone, has the keyboard. */
  editing: boolean;
  /** Whether the connection is lost. */
  lost: boolean;
  /** Whether the browser has a function that writes the device's clipboard. */
  clipboard: boolean;
  /** Whether text of the session is selected. */
  marked: boolean;
  /** Whether Snapshot mode is on. */
  snapshot: boolean;
};

/** Why Copy session clipboard cannot run in this browser now. Else the web monitor says whether it can. */
function copies({ clipboard, lost }: Now): string | undefined {
  if (!clipboard) {
    return NO_CLIPBOARD;
  }
  return lost ? NOT_CONNECTED : undefined;
}

/** Why Copy selection cannot run now: it copies what this page shows, of which the web monitor knows nothing. */
function selects({ clipboard, marked, snapshot }: Now): string | null {
  if (!clipboard) {
    return NO_CLIPBOARD;
  }
  return marked || snapshot ? null : NO_TEXT;
}

const wide = ({ wide }: Now) => (wide ? undefined : WIDE_ONLY);

/** Why a command that the page judges cannot run. Null when it can, whatever the web monitor says, which knows nothing of the drawer. */
const HERE: Record<string, ((now: Now) => string | null | undefined) | undefined> = {
  "clipboard.copy": copies,
  "selection.copy": selects,
  // It is of the page, whatever that shows.
  "session.snapshot": () => null,
  "drawers.toggle": wide,
  "sessions.collapse": wide,
  "session.revert_field": ({ editing }) => (editing ? null : EDITOR_ONLY),
  "web.font_smaller": (now) => (now.enlarges(-1) ? undefined : "This is the smallest size"),
  "web.font_larger": (now) => (now.enlarges(1) ? undefined : "This is the largest size"),
};

/** Why `command` cannot run on `aim` now. Nothing when it can. */
export function unable(command: Command, aim: Aim, now: Now): string | undefined {
  if (LATER.has(command.id)) {
    return NOT_YET;
  }
  const here = HERE[command.id]?.(now);
  return here === null ? undefined : (here ?? astray(command, aim, now));
}

/** Why `command` cannot run on its session of `aim`. The web monitor judges the session that is selected now. */
function astray(command: Command, aim: Aim, now: Now): string | undefined {
  const { id, session } = command;
  const on = session ? aim[session] : now.selected;
  return on === now.selected ? now.told.get(id) : beside(command, now.listed(on));
}

/**
 * Why a command cannot run on a session that is not selected now, `listed`
 * or not. One that sends a key is for no such session, and one whose session
 * is gone is for none.
 */
function beside({ id, session }: Command, listed: boolean): string | undefined {
  if (session === "selected" || !listed) {
    return NO_SESSION;
  }
  // The take control screen is the selected session's alone.
  return id === "session.take_control" ? NO_SCREEN : undefined;
}

/** What the user presses for `key` of `command` in `mode`: a command's key inside one element is alone, and one that is pressed after `prefix` says so. */
function pressing({ scope }: Command, key: string, mode: Mode, prefix: string): string {
  return scope !== "everywhere" || alone(mode, key) ? key : `${prefix} then ${key}`;
}

/** The keys of `command` as the palette names them, spelled for `mode`. The prefix twice sends it. */
export function spelled(command: Command, mode: Mode, prefix: string): string[] {
  const own = command.keys.map(({ key, source }) => {
    const pressed = pressing(command, key, mode, prefix);
    return source === "fixed" ? `${pressed} (fixed)` : pressed;
  });
  return command.id === "session.send_prefix" ? [`${prefix} then ${prefix}`, ...own] : own;
}

/**
 * The keys of `command` as the palette lists them. The links dialog is
 * closed while the palette is open, so the key of a relay command says where
 * it acts, as the monitor library's `spelled_over` does: `P in the dialog`.
 */
export function listed(command: Command, mode: Mode, prefix: string): string[] {
  const keys = spelled(command, mode, prefix);
  return command.scope === "links_dialog" ? keys.map((key) => `${key} in the dialog`) : keys;
}

/** The keys that the web monitor told, as far as naming one goes. */
export type Bound = { prefix: string; commands: readonly Command[] };

/** What the user presses in `mode` for the command `id`, by its first key. Nothing when it has none. */
export function first(id: string, { prefix, commands }: Bound, mode: Mode): string | undefined {
  const command = commands.find((command) => command.id === id);
  const key = command?.keys[0]?.key;
  return command && key !== undefined ? pressing(command, key, mode, prefix) : undefined;
}

/** The hint of the palette, which names its first key. Empty where it has none. */
export function hint(bindings: Bound | undefined, mode: Mode): string {
  const key = bindings && first("palette", bindings, mode);
  return key === undefined ? "" : `${key}: Commands`;
}
