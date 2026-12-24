// The keys by which the page's own commands run while the web monitor sends
// no key table: the default ones of Direct mode (docs/tui/keyboard.md), for
// the commands the page has. The library's table, with the prefix, Prefixed
// mode and the user's own keys, takes this function's place with #1391.
import type { Preferences } from "./messages";

/** A command by its ID in the monitor library. */
export type Command = "sessions.focus" | "sessions.large" | "drawers.toggle";

const DEFAULTS: Record<string, Command> = {
  s: "sessions.focus",
  g: "sessions.large",
  o: "drawers.toggle",
};

/** A key press, as the browser describes it. */
export type Press = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey" | "shiftKey">;

/** Whether `Ctrl` is held, and no other modifier. */
function ctrl({ ctrlKey, altKey, metaKey, shiftKey }: Press): boolean {
  return ctrlKey && !(altKey || metaKey || shiftKey);
}

/** The command that `press` runs in the key mode `mode`, if it runs one. */
export function command(press: Press, mode: Preferences["key_mode"]): Command | undefined {
  // Caps Lock makes the letter a capital and is no modifier.
  return mode === "direct" && ctrl(press) ? DEFAULTS[press.key.toLowerCase()] : undefined;
}
