// What the key bindings screen does with the keys of the commands (WKEY-03
// and WKEY-04; docs/tui/keyboard.md, "Key bindings screen"): it captures a
// key for a command, asks before a key is taken from another command and
// before every command is reset, and says what a change came to, in the
// TUI's words. The web monitor judges each key and saves each change, and
// the new keys come from it as they do to every web view: nothing here
// changes a key.
//
// One request is asked for at a time. A captured key that waits for its
// answer lets no other key through. What a lost connection did not answer is
// not asked again.
import { replaced } from "./browser-keys";
import { counts, spoken } from "./keys";
import type { Bindings, Result } from "./messages";
import type { Key } from "./typing";

/** A command of the monitor library, with its keys. */
export type Bindable = Bindings["commands"][number];

/** A request that changes the keys: its type and its fields. */
export type Change =
  | ["binding_set", { command: string; key: string; replace: boolean }]
  | ["binding_remove", { command: string; key: string }]
  | ["binding_reset", { command: string | null }];

/** What the confirmation shows. */
export type Question = { title: string; asks: string; does: string };

/** What the screen is doing, besides showing the keys. */
type Doing =
  | { is: "capturing"; command: string; refused: string }
  /** The request `id` waits for its answer. One of a captured key has that. */
  | { is: "waiting"; id: number; captured: { command: string; key: string } | undefined }
  | { is: "replacing"; command: string; key: string; from: string }
  | { is: "resetting" };

const TAKE = "session.take_control";
const RESET_ALL: Question = {
  title: "Reset all",
  asks: "Reset every command's keys to their defaults? This changes the keys of every web view at once, and of every TUI when it next starts.",
  does: "Reset all",
};

/** Why the keys of `command` cannot be changed, if they cannot. */
export function unchangeable({ id, source }: Bindable): string | undefined {
  if (id === TAKE) {
    return "Set client.take_control_key instead";
  }
  return source === "fixed" ? "Its key is fixed" : undefined;
}

/** What the user is to know of the key `key` of a command: why it may not reach the page, and what of the browser it takes the place of. */
export function notes({ key, warnings }: Bindable["keys"][number], mac: boolean): string[] {
  const instead = replaced(key, mac);
  return instead === undefined ? warnings : [...warnings, `Replaces the browser's ${instead}`];
}

/** What the screen says of `command` besides its keys. */
export function details(command: Bindable, mac: boolean): string {
  const keys = command.keys.flatMap((bound) => {
    const said = notes(bound, mac);
    return said.length > 0 ? [`${bound.key}: ${said.join(", ")}`] : [];
  });
  const ignored = command.ignored ? ["Its saved keys cannot be used and are ignored"] : [];
  return [...ignored, ...keys, ...[unchangeable(command) ?? []].flat()].join("; ");
}

export class Rebinding {
  /** Each command by its ID. */
  private commands = new Map<string, Bindable>();
  private doing: Doing | undefined;
  /** The key that was bound last, while that is still to be said. */
  private bound: { command: string; key: string } | undefined;
  private message = "";

  /** `send` asks the web monitor for a change and returns the request's number, or nothing when the connection is lost. */
  constructor(
    private readonly send: (change: Change) => number | undefined,
    private readonly mac: boolean,
  ) {}

  /** The web monitor told the commands and their keys. */
  told(commands: readonly Bindable[]): void {
    this.commands = new Map(commands.map((command) => [command.id, command]));
  }

  /** Whether the next key is for the screen: it is captured, or one that was is not judged yet. */
  get captures(): boolean {
    const { doing } = this;
    return this.capturing !== undefined || (doing?.is === "waiting" && doing.captured !== undefined);
  }

  /** The command that a key is captured for, if one is. */
  private get capturing(): string | undefined {
    return this.doing?.is === "capturing" ? this.doing.command : undefined;
  }

  /** Whether a request waits for its answer. */
  get waits(): boolean {
    return this.doing?.is === "waiting";
  }

  /** What the confirmation shows, while there is one. */
  get asks(): Question | undefined {
    const { doing } = this;
    if (doing?.is === "replacing") {
      return this.replacing(doing);
    }
    return doing?.is === "resetting" ? RESET_ALL : undefined;
  }

  /** What the screen says of what the user does, or did last. */
  get says(): string {
    const { doing, bound, message } = this;
    if (doing?.is === "capturing") {
      const { command, refused } = doing;
      return refused ? `${refused}; press another key` : `Press a key for ${this.name(command)}; Escape cancels`;
    }
    return bound ? this.done(bound) : message;
  }

  /** The user is to press a key for `command`. */
  change(command: Bindable): void {
    if (this.changes(command)) {
      this.doing = { is: "capturing", command: command.id, refused: "" };
    }
  }

  /** The user removes the last key of `command`. */
  remove(command: Bindable): void {
    const key = command.keys.at(-1)?.key;
    if (this.changes(command) && key !== undefined) {
      this.make(["binding_remove", { command: command.id, key }]);
    }
  }

  /** The user gives `command` its default keys again. */
  reset({ id }: Bindable): void {
    this.over();
    this.make(["binding_reset", { command: id }]);
  }

  /** The user wants every command reset, which is asked first. */
  resetAll(): void {
    this.over();
    this.doing = { is: "resetting" };
  }

  /** `press` was made. Whether it is the screen's, which captures it. */
  press(press: Key & Pick<KeyboardEvent, "repeat">): boolean {
    const { capturing } = this;
    const takes = this.captures && counts(press);
    // A key that is held down began before, or was captured already. One that
    // was captured may not be judged yet, and this one is then let go.
    if (takes && capturing !== undefined && !press.repeat) {
      this.captured(capturing, press);
    }
    return takes;
  }

  /** The user confirmed what was asked. */
  confirms(): void {
    const { doing } = this;
    if (doing?.is === "replacing") {
      this.sets(doing.command, doing.key, true);
    } else if (doing?.is === "resetting") {
      this.make(["binding_reset", { command: null }]);
    }
  }

  /** The screen captures nothing and asks nothing any more. */
  cancels(): void {
    this.doing = undefined;
  }

  /** What was said was read: the user goes on. */
  over(): void {
    this.message = "";
    this.bound = undefined;
  }

  /** Another connection is there. What the one before did not answer, it never will. */
  renews(): void {
    if (this.doing?.is === "waiting") {
      this.cancels();
    }
  }

  /** The web monitor answered a request, which may be this screen's. */
  answered({ id, error }: Result): void {
    const { doing } = this;
    if (doing?.is !== "waiting" || doing.id !== id) {
      return;
    }
    this.cancels();
    if (error) {
      this.refused(error, doing.captured);
    } else {
      this.bound = doing.captured;
    }
  }

  /** What a change that was not done, or not saved, comes to. */
  private refused({ code, text }: NonNullable<Result["error"]>, captured: { command: string; key: string } | undefined): void {
    const why = text ?? "";
    if (code === "not_saved") {
      this.message = `Could not save key bindings: ${why}. The change holds until the web monitor restarts.`;
    } else if (captured) {
      // The text of a conflict is the ID of the command that has the key.
      const taken = code === "conflict";
      this.doing = taken ? { is: "replacing", ...captured, from: why } : { is: "capturing", command: captured.command, refused: why };
    } else {
      this.message = why;
    }
  }

  /** Whether the keys of `command` can be changed. The user is told why not. */
  private changes(command: Bindable): boolean {
    this.over();
    this.message = unchangeable(command) ?? "";
    return this.message === "";
  }

  /** `press` is the key that is captured for `command`. */
  private captured(command: string, press: Key): void {
    if (press.key === "Escape") {
      this.cancels();
    } else {
      this.sets(command, spoken(press, this.mac), false);
    }
  }

  private sets(command: string, key: string, replace: boolean): void {
    this.make(["binding_set", { command, key, replace }], { command, key });
  }

  /** Asks for `change`, which may bind a `captured` key. Nothing is under way when the connection is lost. */
  private make(change: Change, captured?: { command: string; key: string }): void {
    const id = this.send(change);
    this.doing = id === undefined ? undefined : { is: "waiting", id, captured };
  }

  private name(id: string): string {
    return this.commands.get(id)?.name ?? id;
  }

  private replacing({ key, from }: { key: string; from: string }): Question {
    const name = this.name(from);
    const last = this.commands.get(from)?.keys.length === 1 ? " It will then be reachable only from the command palette." : "";
    return { title: "Replace key", asks: `${key} is bound to ${name}. Replace it? ${name} will lose this key.${last}`, does: "Replace" };
  }

  /** What is said of a key that was bound: that, and what the user is to know of it. */
  private done({ command, key }: { command: string; key: string }): string {
    const bound = this.commands.get(command)?.keys.find((one) => one.key === key);
    return [`${key} is bound to ${this.name(command)}`, ...(bound ? notes(bound, this.mac) : [])].join(". ");
  }
}
