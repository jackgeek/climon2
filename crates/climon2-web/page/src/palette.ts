// What the command palette lists and which of its entries is highlighted, by
// the TUI's rules (docs/for-humans/behaviour/monitor/keys.md, "Command
// palette"). A changed query highlights the first entry, and the highlight
// stops at either end. The commands that were run come first while the query
// is empty. They are kept until the page is loaded again and no longer. The
// key bindings screen lists the commands by the same rules, but in groups.
import type { Command } from "./commands";
import { type Ranked, ranked } from "./ranking";

export class Palette<One extends Pick<Command, "id" | "name"> = Command> {
  /** The entries, in their order. */
  listed: Ranked<One>[] = [];
  private at = 0;
  private commands: readonly One[] = [];
  private query = "";

  /**
   * `recent` holds the IDs of the commands that were run, the latest first.
   * `order` gives the entries that a query finds, in their order.
   */
  constructor(
    private readonly recent: string[],
    private readonly order: (query: string, commands: readonly One[], recent: readonly string[]) => Ranked<One>[] = ranked,
  ) {}

  /** The highlighted entry's command, if there is an entry. */
  get highlighted(): One | undefined {
    return this.listed[this.at]?.command;
  }

  /** The commands are `commands` now. The highlight stays on its command. */
  told(commands: readonly One[]): void {
    const { highlighted } = this;
    this.commands = commands;
    this.lists();
    this.at = Math.max(0, this.listed.findIndex(({ command }) => command.id === highlighted?.id));
  }

  /** The query is `query` now. */
  search(query: string): void {
    this.query = query;
    this.at = 0;
    this.lists();
  }

  /** The user moved the highlight `by` entries. */
  move(by: number): void {
    this.at = Math.max(0, Math.min(this.at + by, this.listed.length - 1));
  }

  /** The user went to the command `id`, if it is listed. */
  point(id: string | undefined): void {
    const at = this.listed.findIndex(({ command }) => command.id === id);
    this.at = at < 0 ? this.at : at;
  }

  /** The command `id` ran from the palette. */
  ran(id: string): void {
    const others = this.recent.filter((one) => one !== id);
    this.recent.splice(0, Infinity, id, ...others);
  }

  private lists(): void {
    this.listed = this.order(this.query, this.commands, this.recent);
  }
}
