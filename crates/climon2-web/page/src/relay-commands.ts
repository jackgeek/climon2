// The relay commands as the palette runs them (WLINK-06 of the web monitor
// acceptance documents; links-dialog.md of the terminal monitor, "From the
// palette"). One that is chosen there opens the links dialog and does
// nothing to a relay: Pair opens its form for a new relay, and each other
// has the keyboard on its button, where the user chooses the relay and
// presses it. links-dialog.ts draws that, and the view opens the dialog.
import type { RelayCommand } from "./messages";

/** The relay command of each command of the monitor library that is the dialog's. */
export const RELAY: Record<string, RelayCommand | undefined> = {
  "links.pair": "pair",
  "links.edit": "edit",
  "links.disconnect": "disconnect",
  "links.reconnect": "reconnect",
  "links.forget": "forget",
};

/** What the view does for each relay command that is chosen: `opens` has the dialog open for it. */
export function chosen(opens: (command: RelayCommand) => void): Record<string, () => void> {
  const does = Object.entries(RELAY).map(([id, command]) => [id, () => opens(command as RelayCommand)]);
  return Object.fromEntries(does) as Record<string, () => void>;
}

/**
 * The command whose button has the keyboard as the dialog opens for
 * `command`, where `applies` are the commands of the highlighted relay.
 * None, and so Close, where the command is not one of them, where no relay
 * is highlighted, and once the connection is `lost`, when no button can be
 * pressed. Pair has a form, and no button of a relay.
 */
export function focused(command: RelayCommand, applies: readonly RelayCommand[] | undefined, lost: boolean): RelayCommand | undefined {
  if (lost || command === "pair") {
    return undefined;
  }
  return applies?.includes(command) ? command : undefined;
}
