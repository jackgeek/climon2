// Draws the key bindings screen, a panel of both layouts, with its
// confirmation, and brings what the user does in it to the parts that decide:
// the field to search.ts, what is listed and highlighted to palette.ts, and
// what a key captured or a button pressed does to rebinding.ts. A changed key
// comes back from the web monitor, and is drawn then.
//
// While a key is captured the list has the keyboard, not the field, so that
// no input method takes the key, and the view brings every key here first. On
// a device that is used by touch the keys are shown and not changed: it has no
// keyboard to press them on.
import { keeps, replaced } from "./browser-keys";
import { step } from "./browsing";
import { spelled } from "./commands";
import { aimed, deletes } from "./delete";
import { inSight } from "./large-list";
import type { Bindings, Result } from "./messages";
import { Palette } from "./palette";
import { marked } from "./palette-panel";
import { type Ranked, grouped } from "./ranking";
import { type Bindable, type Change, Rebinding, details, notes } from "./rebinding";
import type { Mode } from "./routing";
import { LIMIT, Query } from "./search";
import { type Key, isTaken } from "./typing";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the screen asks of the view. */
export type Around = {
  /** Asks the web monitor for `change`: the request's number, or nothing while the connection is lost, which the user is told. */
  changes(change: Change): number | undefined;
  /** What the screen asks or captures may be another thing now. */
  changed(): void;
};

/** The buttons, in their order. */
const BUTTONS = ["keys-change", "keys-remove", "keys-reset", "keys-reset-all"];
/** Where the arrow keys go along them. */
const ALONG = new Map([
  ["ArrowLeft", -1],
  ["ArrowRight", 1],
]);
/** A character that is typed, and so belongs in the search. A space presses the button. */
const TYPED = /^\S$/u;

const part = (tag: string, className: string) => {
  const made = document.createElement(tag);
  made.className = className;
  return made;
};

/** The item of the command `id`, which says nothing yet. */
function made(id: string): HTMLElement {
  const item = part("li", "bound");
  item.id = `binding-${id}`;
  item.setAttribute("role", "option");
  item.append(...["name", "direct", "prefixed", "source"].map((column) => part("span", column)));
  return item;
}

/** The heading of a group. */
function heading(group: string): HTMLElement {
  const item = part("li", "group");
  item.setAttribute("role", "presentation");
  item.textContent = group;
  return item;
}

export class KeysPanel {
  private readonly field = element("keys-search") as HTMLInputElement;
  private readonly host = element("keys-rows");
  private readonly query = new Query(this.field);
  private readonly palette = new Palette<Bindable>([], grouped);
  private readonly rebinding: Rebinding;
  /** The item of each command. One stays the same while it is pressed, whatever is told meanwhile. */
  private readonly items = new Map<string, HTMLElement>();
  /** Whether the screen is on the page. Nothing of it is drawn while it is not. */
  private shown = false;
  private prefix = "";
  private notice = "";
  private touch = false;
  /** Whether the list has the keyboard for a key to be captured. */
  private held = false;

  constructor(
    private readonly around: Around,
    private readonly mac: boolean,
    signal: AbortSignal,
  ) {
    const { field, host, query, palette } = this;
    this.rebinding = new Rebinding((change) => around.changes(change), mac);
    element("keys-kept").textContent = keeps(mac);
    const searches = () => {
      this.rebinding.over();
      palette.search(query.text);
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
    element("pane-keys").addEventListener("keydown", (event) => this.key(event), { signal });
    // The field keeps the keyboard.
    host.addEventListener("mousedown", (event) => event.preventDefault(), { signal });
    host.addEventListener("click", ({ target }) => this.clicked(target as Element), { signal });
    const does = [
      () => this.on((command) => this.rebinding.change(command)),
      () => this.on((command) => this.rebinding.remove(command)),
      () => this.on((command) => this.rebinding.reset(command)),
      () => this.acts(() => this.rebinding.resetAll()),
    ];
    for (const [at, act] of does.entries()) {
      element(BUTTONS[at]).addEventListener("click", act, { signal });
    }
    this.hearsConfirmation(signal);
  }

  /** The screen opens, with no search. */
  open(): void {
    this.query.clear();
    this.palette.search("");
    this.shows(true);
  }

  /** The keys are those of `bindings` now, pressed in `mode`. The screen is `open`, and is only read on a `touch` device. */
  draw(open: boolean, bindings: Bindings | undefined, touch: boolean): void {
    const { rebinding } = this;
    const commands = bindings?.commands ?? [];
    this.prefix = bindings?.prefix ?? "";
    this.notice = bindings?.notice ?? "";
    this.shown = open;
    this.touch = touch;
    this.palette.told(commands);
    rebinding.told(commands);
    if (!open || (touch && rebinding.captures)) {
      rebinding.cancels();
      rebinding.over();
    }
    this.shows();
  }

  /** The screen is closed, and keeps no search. */
  close(): void {
    this.query.clear();
    this.palette.search("");
  }

  /** Whether the confirmation is to be open. */
  get asks(): boolean {
    return this.rebinding.asks !== undefined;
  }

  /** `press` was made while the screen is on top. Whether it was captured. */
  captures(press: Key & Pick<KeyboardEvent, "repeat">): boolean {
    const captured = this.rebinding.press(press);
    if (captured) {
      this.shows();
    }
    return captured;
  }

  /** The confirmation is closed unanswered. */
  cancels(): void {
    this.rebinding.cancels();
  }

  /** Another connection is there. */
  renews(): void {
    this.rebinding.renews();
  }

  /** The web monitor answered a request. */
  answered(result: Result): void {
    this.rebinding.answered(result);
    this.shows();
  }

  private hearsConfirmation(signal: AbortSignal): void {
    element("rebind-confirm").addEventListener(
      "click",
      () => {
        this.rebinding.confirms();
        this.shows();
        this.around.changed();
      },
      { signal },
    );
    element("rebind-panel").addEventListener(
      "keydown",
      (event) => {
        const to = aimed(event, "rebind");
        if (to) {
          event.preventDefault();
          element(to).focus();
        }
      },
      { signal },
    );
  }

  /** Does `act` with the highlighted command, if there is one. */
  private on(act: (command: Bindable) => void): void {
    const { highlighted } = this.palette;
    if (highlighted) {
      this.acts(() => act(highlighted));
    }
  }

  /** Does `act`, which the user asks for, unless the keys are only shown or a change is under way. */
  private acts(act: () => void): void {
    if (!this.touch && !this.rebinding.waits) {
      act();
      this.shows();
      this.around.changed();
    }
  }

  private clicked(target: Element): void {
    const id = target.closest(".bound")?.id.replace("binding-", "");
    this.rebinding.over();
    this.palette.point(id);
    this.shows();
  }

  private key(event: KeyboardEvent): void {
    if (isTaken(event)) {
      return;
    }
    const { field, host } = this;
    const button = BUTTONS.indexOf((event.target as Element).id);
    const by = step(event, inSight(host));
    if (by !== undefined) {
      event.preventDefault();
      this.rebinding.over();
      this.palette.move(by);
      this.shows(true);
      field.focus();
    } else if (deletes(event, event.target === field ? field : undefined)) {
      event.preventDefault();
      this.on((command) => this.rebinding.remove(command));
    } else if (button >= 0) {
      this.along(event, button);
    } else if (event.key === "Enter") {
      event.preventDefault();
      this.on((command) => this.rebinding.change(command));
    }
  }

  /** A key was pressed on the button `at`: an arrow goes to the one beside it, and what is typed goes to the search. */
  private along(event: KeyboardEvent, at: number): void {
    const by = ALONG.get(event.key);
    if (by !== undefined) {
      event.preventDefault();
      element(BUTTONS[(at + by + BUTTONS.length) % BUTTONS.length]).focus();
    } else if (TYPED.test(event.key) && !(event.ctrlKey || event.altKey || event.metaKey)) {
      this.field.focus();
    }
  }

  /** Draws the screen as it is now, scrolled to the highlighted command if the user has `moved` it. */
  private shows(moved = false): void {
    if (!this.shown) {
      return;
    }
    const { field, host, palette, prefix, rebinding, mac } = this;
    const { highlighted } = palette;
    this.rows();
    field.setAttribute("aria-activedescendant", highlighted ? `binding-${highlighted.id}` : "");
    element("keys-said").textContent = this.said();
    element("keys-details").textContent = highlighted ? details(highlighted, mac) : "";
    element("keys-notice").textContent = this.notice;
    const instead = replaced(prefix, mac);
    element("keys-prefix").textContent = `Browser keys. Prefix: ${prefix}${instead ? ` (replaces the browser's ${instead})` : ""}`;
    element("keys-acts").hidden = this.touch;
    element("keys-touch").hidden = !this.touch;
    const { title = "", asks = "", does = "" } = rebinding.asks ?? {};
    element("rebind-title").textContent = title;
    element("rebind-asks").textContent = asks;
    element("rebind-confirm").textContent = does;
    this.holds(rebinding.captures);
    if (moved) {
      host.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    }
  }

  /** What the screen says: of a key and a change first, and then of the search. */
  private said(): string {
    const { palette, query, rebinding } = this;
    if (rebinding.says) {
      return rebinding.says;
    }
    if (query.refused) {
      return `Search is limited to ${LIMIT} bytes`;
    }
    return query.text !== "" && palette.listed.length === 0 ? "No command matches" : "";
  }

  /** The list has the keyboard for as long as a key is captured, and then the field has it. */
  private holds(held: boolean): void {
    const { field, host } = this;
    if (held === this.held) {
      return;
    }
    this.held = held;
    if (held) {
      // What is disabled does not keep the keyboard.
      host.focus();
    }
    for (const id of BUTTONS) {
      (element(id) as HTMLButtonElement).disabled = held;
    }
    field.disabled = held;
    if (!held) {
      field.focus();
    }
  }

  private rows(): void {
    const { host, palette } = this;
    let group = "";
    const rows = palette.listed.flatMap((entry) => {
      const item = this.item(entry, entry.command === palette.highlighted);
      const first = entry.command.group !== group;
      group = entry.command.group;
      return first ? [heading(group), item] : [item];
    });
    const same = (row: HTMLElement, at: number) => row === host.children[at] || row.isEqualNode(host.children[at]);
    if (rows.length !== host.children.length || !rows.every(same)) {
      host.replaceChildren(...rows);
    }
  }

  /** The entry's item: the name of its command, its keys in both modes, and where they come from. */
  private item({ command, letters }: Ranked<Bindable>, highlighted: boolean): HTMLElement {
    const item = this.items.get(command.id) ?? made(command.id);
    this.items.set(command.id, item);
    const [name, direct, prefixed, source] = item.children;
    name.replaceChildren(...marked(command.name, letters));
    direct.textContent = this.keys(command, "direct");
    prefixed.textContent = this.keys(command, "prefixed");
    source.textContent = command.ignored ? `${command.source} (saved keys ignored)` : command.source;
    item.setAttribute("aria-selected", `${highlighted}`);
    // The line under the list is of the highlighted command, and is read with it.
    item.setAttribute("aria-describedby", highlighted ? "keys-details" : "");
    const said = [`Direct: ${direct.textContent || "none"}`, `Prefixed: ${prefixed.textContent || "none"}`, `Source: ${source.textContent}`];
    item.setAttribute("aria-label", [command.name, ...said].join(". "));
    return item;
  }

  /** The keys of `command` in `mode`. One that there is something to know of has a mark, and the line under the list says it. */
  private keys(command: Bindable, mode: Mode): string {
    const { mac, prefix } = this;
    // Send prefix has the prefix itself first, which is none of its keys.
    const names = spelled(command, mode, prefix);
    const extra = names.length - command.keys.length;
    const mark = (at: number) => (at >= extra && notes(command.keys[at - extra], mac).length > 0 ? "*" : "");
    return names.map((name, at) => name + mark(at)).join(", ");
  }
}
