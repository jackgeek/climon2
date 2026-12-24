// Draws the sessions as plain rows, each a button that chooses its session.
// What a session says of itself is text from a program, perhaps on another
// machine: it is only ever set as the text of an element, never as markup.
//
// A row that is drawn already is changed in place, so that a click or the
// keyboard focus on it outlives the news about it.
import type { Row } from "./messages";
import { label } from "./rows";

/** What the list is told besides its rows. */
export type Choice = {
  /** The session reference of the session that is selected, if any. */
  selected: string | null;
  /** The user chose `session`. */
  choose(session: string): void;
};

/** The parts of a drawn row. */
type Drawn = { item: HTMLElement; button: HTMLElement; label: HTMLElement; status: HTMLElement };

/** Each list's rows that are drawn, by their sessions. */
const lists = new WeakMap<HTMLElement, Map<string, Drawn>>();

/** A row for `session`, with no text yet. */
function made(host: HTMLElement, session: string, choose: Choice["choose"]): Drawn {
  const element = (name: string) => host.ownerDocument.createElement(name);
  // Each text keeps its writing direction to itself.
  const row = {
    item: element("li"),
    button: element("button"),
    label: element("bdi"),
    status: element("bdi"),
  };
  row.button.setAttribute("type", "button");
  row.button.addEventListener("click", () => choose(session));
  row.button.append(row.label, " ", row.status);
  row.item.append(row.button);
  return row;
}

/** Makes the list `host` show `rows` and nothing else. */
export function draw(host: HTMLElement, rows: Row[], { selected, choose }: Choice): void {
  const before = lists.get(host);
  const drawn = new Map<string, Drawn>();
  for (const row of rows) {
    const { session } = row;
    const shown = before?.get(session) ?? made(host, session, choose);
    shown.label.textContent = label(row);
    shown.status.textContent = row.status;
    shown.button.setAttribute("aria-current", `${session === selected}`);
    drawn.set(session, shown);
  }
  lists.set(host, drawn);
  placed(host, [...drawn.values()].map(({ item }) => item));
}

/**
 * Makes `items` the children of `host`, in order. Nothing is moved when they
 * are that already. One that is moved loses the keyboard focus, so it is
 * given back.
 */
function placed(host: HTMLElement, items: HTMLElement[]): void {
  if (items.length === host.children.length && items.every((item, at) => item === host.children[at])) {
    return;
  }
  const focused = host.ownerDocument.activeElement as HTMLElement | null;
  host.replaceChildren(...items);
  if (host.contains(focused)) {
    focused?.focus();
  }
}
