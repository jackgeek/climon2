// What each key does, one key after another: the monitor library's rules
// (docs/for-humans/behaviour/monitor/keys.md, "Routing a key"), which every
// monitor follows. The web monitor tells the table (`bindings`). The page
// resolves by it itself, because a browser must be told during the key press
// whether to keep its own action. The file of cases that the library
// generates tests this file and the library alike.
//
// A key has the library's name here (keys.ts), and none where the library
// has no name for it. Nothing here has a timer: a prefix waits for the key
// after it for as long as that takes.
import type { Bindings, Preferences } from "./messages";

export type Mode = Preferences["key_mode"];
/** Where the keys of a command act: everywhere, or inside one element alone. */
export type Scope = Bindings["commands"][number]["scope"];

/**
 * What a key does: it waits for the key after it, goes to the session, goes
 * there after the prefix that waited, or runs the command with an ID.
 */
export type Resolved = "wait" | "send" | "send_prefixed" | { run: string };

/** The prefix and every command's keys. */
export class Keymap {
  readonly prefix: string;
  /** The command that has each key, by the key's name, in each scope. */
  private readonly bound = new Map<Scope, Map<string, string>>();

  constructor({ prefix, commands }: Pick<Bindings, "prefix" | "commands">) {
    this.prefix = prefix;
    for (const { id, scope, keys } of commands) {
      const held = this.bound.get(scope) ?? new Map<string, string>();
      this.bound.set(scope, held);
      for (const { key } of keys) {
        held.set(key, held.get(key) ?? id);
      }
    }
  }

  /** The command whose key `key` is in `scope`. */
  command(scope: Scope, key: string | undefined): string | undefined {
    return key === undefined ? undefined : this.bound.get(scope)?.get(key);
  }

  /** What `key` does in `mode`, with a prefix `pending` before it or not. */
  resolve(mode: Mode, pending: boolean, key: string | undefined): Resolved {
    if (key === this.prefix) {
      return pending ? "send" : "wait";
    }
    const run = this.command("everywhere", key);
    return run === undefined ? unbound(pending) : runs(run, alone(mode, key as string) !== pending);
  }
}

/** What a key that no command has does, with a prefix `pending` before it or not. */
function unbound(pending: boolean): Resolved {
  return pending ? "send_prefixed" : "send";
}

/** What a key of the command `run` does: it runs by its key alone or by that after the prefix, never by both. */
function runs(run: string, now: boolean): Resolved {
  return now ? { run } : "send";
}

/** Whether a command's `key` runs it by itself in `mode`. */
function alone(mode: Mode, key: string): boolean {
  return mode === "direct" && /^(Ctrl|Alt)\+/.test(key);
}

/** Where routing stands between two keys. */
export class Routing {
  /** Whether a prefix waits for the key after it. */
  pending = false;
  /** Whether the next key goes to the session, whatever it is bound to. */
  sending = false;

  constructor(
    private keymap: Keymap,
    private mode: Mode,
  ) {}

  /** What `key` does. One without a name is no command's. */
  press(key: string | undefined): Resolved {
    if (this.sending) {
      this.sending = false;
      return "send";
    }
    const resolved = this.keymap.resolve(this.mode, this.pending, key);
    this.pending = resolved === "wait";
    return resolved;
  }

  /** The selected session, what covers it, or control changed. */
  retarget(): void {
    this.pending = false;
    this.sending = false;
  }

  /** The user pastes. Whether the session gets a prefix that waited, before what is pasted. */
  paste(): boolean {
    const { pending } = this;
    this.retarget();
    return pending;
  }

  /** Send next key to session ran. */
  sendNext(): void {
    this.sending = true;
  }

  /** The keys after this one are resolved in `mode`. */
  switch(mode: Mode): void {
    this.mode = mode;
  }

  /** The keys after this one are resolved by `keymap`. */
  rebind(keymap: Keymap): void {
    this.keymap = keymap;
  }
}
