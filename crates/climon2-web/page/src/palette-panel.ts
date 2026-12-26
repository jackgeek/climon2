// Draws the command palette, a panel of both layouts, and brings what the
// user does in it to the parts that decide: the field to search.ts, what is
// listed and highlighted to palette.ts. What can run, and what a command
// does, is the view's to say. The keyboard stays in the field while the arrow
// and page keys move the highlight. A name is only ever set as text.
import { step } from "./browsing";
import type { Command } from "./commands";
import { inSight } from "./large-list";
import { Palette } from "./palette";
import type { Ranked } from "./ranking";
import { LIMIT, Query } from "./search";
import { isTaken } from "./typing";
import { plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the palette asks of the view. */
export type Around = {
  /** The IDs of the commands that were run from the palette, the latest first. */
  recent: string[];
  /** Why `command` cannot run now. Nothing when it can. */
  unable(command: Command): string | undefined;
  /** The keys of `command`, by their names. */
  keys(command: Command): string[];
  /** What is said after the name of `command` of how it stands. */
  stands(command: Command): string;
  /** The user ran `command`. */
  runs(command: Command): void;
};

/** `name` with the letters at the places `letters` marked. */
export function marked(name: string, letters: readonly number[]): Node[] {
  return [...name].map((letter, at) => {
    if (!letters.includes(at)) {
      return document.createTextNode(letter);
    }
    const mark = document.createElement("mark");
    mark.textContent = letter;
    return mark;
  });
}

/** The item of the command `id`, which says nothing yet. */
function made(id: string): HTMLElement {
  const [item, name, beside] = ["li", "span", "span"].map((tag) => document.createElement(tag));
  item.id = `command-${id}`;
  item.setAttribute("role", "option");
  name.className = "name";
  beside.className = "beside";
  item.append(name, " ", beside);
  return item;
}

export class PalettePanel {
  private readonly field = element("palette-search") as HTMLInputElement;
  private readonly host = element("palette-rows");
  private readonly query = new Query(this.field);
  private readonly palette: Palette;
  /** The item of each command. One stays the same while it is pressed, whatever is told meanwhile. */
  private readonly items = new Map<string, HTMLElement>();

  constructor(
    private readonly around: Around,
    signal: AbortSignal,
  ) {
    const { field, host, query } = this;
    this.palette = new Palette(around.recent);
    const searches = () => {
      this.palette.search(query.text);
      this.shows(true);
    };
    field.addEventListener(
      "input",
      () => {
        query.changed();
        searches();
      },
      { signal },
    );
    field.addEventListener(
      "paste",
      (event) => {
        event.preventDefault();
        query.pastes(event.clipboardData?.getData("text/plain") ?? "");
        searches();
      },
      { signal },
    );
    element("pane-commands").addEventListener("keydown", (event) => this.key(event), { signal });
    // The field keeps the keyboard.
    host.addEventListener("mousedown", (event) => event.preventDefault(), { signal });
    host.addEventListener(
      "click",
      ({ target }) => {
        const at = [...host.children].findIndex((item) => item.contains(target as Node));
        this.runs(this.palette.listed[at]?.command);
      },
      { signal },
    );
  }

  /** The palette opens, with no query. */
  open(): void {
    this.query.clear();
    this.palette.search("");
    this.shows(true);
  }

  /** The commands are `commands` now, or what can run or their keys may be others. */
  draw(commands: readonly Command[]): void {
    this.palette.told(commands);
    this.shows();
  }

  /** The palette is closed, and shows nothing. */
  close(): void {
    this.query.clear();
    this.palette.search("");
    this.palette.told([]);
    this.shows();
  }

  /** Draws the palette as it is now, scrolled to the highlighted entry if the user has `moved` it. */
  private shows(moved = false): void {
    const { field, host, query, palette } = this;
    const { listed, highlighted } = palette;
    const items = listed.map((entry) => this.item(entry, entry.command === highlighted));
    if (items.length !== host.children.length || items.some((item, at) => item !== host.children[at])) {
      host.replaceChildren(...items);
    }
    field.setAttribute("aria-activedescendant", highlighted ? `command-${highlighted.id}` : "");
    const none = query.text !== "" && listed.length === 0 ? "No command matches" : "";
    element("palette-said").textContent = query.refused ? `Search is limited to ${LIMIT} bytes` : none;
    if (moved) {
      host.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    }
  }

  /** The entry's item: the name of its command, and its keys or why it cannot run. */
  private item({ command, letters }: Ranked<Command>, highlighted: boolean): HTMLElement {
    const item = this.items.get(command.id) ?? made(command.id);
    this.items.set(command.id, item);
    const [name, beside] = item.children;
    const why = this.around.unable(command);
    item.setAttribute("aria-selected", `${highlighted}`);
    item.setAttribute("aria-disabled", `${why !== undefined}`);
    name.replaceChildren(...marked(command.name, letters), this.around.stands(command));
    plain(beside as HTMLElement, "palette", why ?? this.around.keys(command).join(", "));
    return item;
  }

  private key(event: KeyboardEvent): void {
    if (isTaken(event)) {
      return;
    }
    const by = step(event, inSight(this.host));
    if (by !== undefined) {
      event.preventDefault();
      this.palette.move(by);
      this.shows(true);
      this.field.focus();
    } else if (event.key === "Enter") {
      event.preventDefault();
      this.runs(this.palette.highlighted);
    }
  }

  /** Runs `command`, if there is one and it can run now. */
  private runs(command: Command | undefined): void {
    if (command && this.around.unable(command) === undefined) {
      this.palette.ran(command.id);
      this.around.runs(command);
    }
  }
}
