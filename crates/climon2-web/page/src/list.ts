// Draws the sessions as rows, each a button that chooses its session. The
// sidebar and the large list each have their own. In a collapsed sidebar the
// stylesheet draws the same button as a circle.
// What a session says of itself is text from a program, perhaps on another
// machine: it is only ever set as the text of an element, never as markup.
//
// A row that is drawn already is changed in place, so that a click or the
// keyboard focus on it outlives the news about it.
import { circle } from "./colours";
import type { Row } from "./messages";
import { full } from "./rows";

/** What the list is told besides its rows. */
export type Choice = {
  /** The session reference of the session that is selected, if any. */
  selected: string | null;
  /** The user chose `session`. */
  choose(session: string): void;
  /** The text of each cell of a row, as many for every row. */
  cells(row: Row): string[];
};

/** The parts of a drawn row. */
type Drawn = { item: HTMLElement; button: HTMLElement; cells: HTMLElement[] };

/** Each list's rows that are drawn, by their sessions. */
const lists = new WeakMap<HTMLElement, Map<string, Drawn>>();

/** A row of `count` cells for `session`, with no text yet. */
function made(host: HTMLElement, session: string, count: number, choose: Choice["choose"]): Drawn {
  const element = (name: string) => host.ownerDocument.createElement(name);
  const item = element("li");
  const button = element("button");
  // Each text keeps its writing direction to itself.
  const cells = Array.from({ length: count }, () => element("bdi"));
  button.setAttribute("type", "button");
  button.setAttribute("data-session", session);
  button.addEventListener("click", () => choose(session));
  button.append(...cells.flatMap((cell, at) => (at === 0 ? [cell] : [" ", cell])));
  item.append(button);
  return { item, button, cells };
}

/** What a button says and shows of `row` where it is drawn as a circle. */
function circled(button: HTMLElement, row: Row): void {
  // On a line of its own each text keeps its writing direction to itself.
  const said = `${full(row)}\n${row.status}`;
  const { fill, letter } = circle(row.colour);
  button.setAttribute("title", said);
  button.setAttribute("aria-label", said);
  button.setAttribute("data-letter", row.letter ?? "");
  button.style.setProperty("--circle", fill);
  button.style.setProperty("--letter", letter);
}

/** Makes the list `host` show `rows` and nothing else. */
export function draw(host: HTMLElement, rows: Row[], { selected, choose, cells }: Choice): void {
  const before = lists.get(host);
  const drawn = new Map<string, Drawn>();
  for (const row of rows) {
    const { session } = row;
    const texts = cells(row);
    const shown = before?.get(session) ?? made(host, session, texts.length, choose);
    for (const [at, cell] of shown.cells.entries()) {
      cell.textContent = texts[at];
    }
    circled(shown.button, row);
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
  const focused = host.ownerDocument.activeElement;
  host.replaceChildren(...items);
  if (host.contains(focused)) {
    (focused as HTMLElement).focus();
  }
}
