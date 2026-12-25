// Draws the sessions as rows, each a button that chooses its session. The
// sidebar and the large list each have their own. In a collapsed sidebar the
// stylesheet draws the same button as a circle. A row of the large list is an
// option: the keyboard stays in the search field, which names the highlighted
// one.
// What a session says of itself is text from a program, perhaps on another
// machine: it is only ever set as the text of an element, never as markup.
//
// A row that is drawn already is changed in place, so that a click or the
// keyboard focus on it outlives the news about it.
import { heir } from "./browsing";
import { circle, edge, pill } from "./colours";
import type { Row } from "./messages";
import { type Cell, full } from "./rows";

/** What the list is told besides its rows. */
export type Choice = {
  /** The session reference of the session that is selected, if any. */
  selected: string | null;
  /** The session of the highlighted row, in a list whose keyboard is elsewhere. */
  highlighted?: string | null;
  /** The user chose `session`. */
  choose(session: string): void;
  /** The texts of a row, line by line, as many for every row. */
  lines(row: Row): Cell[][];
  /** What gets the keyboard when the row that has it is gone. */
  refuge: HTMLElement;
  /** The sessions that the user deleted and that are gone. The row at the place of one gets the keyboard, if that had it. */
  deleted?: ReadonlySet<string>;
  /** Whether each new row has the button `⋯` beside it. */
  more?: boolean;
};

/** The parts of a drawn row. */
type Drawn = { item: HTMLElement; button: HTMLElement; cells: HTMLElement[] };

/** Each list's rows that are drawn, by their sessions. */
const lists = new WeakMap<HTMLElement, Map<string, Drawn>>();

/** `parts` with a blank between any two, which parts them for who hears the text. */
function spaced(parts: HTMLElement[]): (HTMLElement | string)[] {
  return parts.flatMap((part, at) => (at === 0 ? [part] : [" ", part]));
}

/**
 * The button beside a row for what else can be done with its session. It
 * does nothing until #1406 gives it something to open: it is disabled, and
 * nobody is told of it who cannot see it. A listbox may hold no button, so
 * that ticket gives the list another role with it (see `option`).
 */
function more(host: HTMLElement): HTMLElement {
  const button = host.ownerDocument.createElement("button");
  const says = { type: "button", class: "more", disabled: "", "aria-hidden": "true" };
  for (const [name, value] of Object.entries(says)) {
    button.setAttribute(name, value);
  }
  button.textContent = "⋯";
  return button;
}

/** A row for `session` with `lines`, and no text yet. */
function made(host: HTMLElement, session: string, lines: Cell[][], choice: Choice): Drawn {
  const element = (name: string) => host.ownerDocument.createElement(name);
  const item = element("li");
  const button = element("button");
  const cells: HTMLElement[] = [];
  const drawn = lines.map((line) => {
    const part = element("span");
    // Each text keeps its writing direction to itself.
    const texts = line.map(() => element("bdi"));
    cells.push(...texts);
    part.append(...spaced(texts));
    return part;
  });
  button.setAttribute("type", "button");
  button.setAttribute("data-session", session);
  button.addEventListener("click", () => choice.choose(session));
  button.append(...spaced(drawn));
  item.append(button, ...(choice.more ? [more(host)] : []));
  return { item, button, cells };
}

/** Gives the text `pilled` the colours of the status `state`, wherever it is a pill. */
export function painted(pilled: HTMLElement, state: string): void {
  const { ink, ground } = pill(state);
  pilled.style.setProperty("color", ink);
  pilled.style.setProperty("background", ground);
}

/** Gives the cells of a drawn row the texts of `lines` and what each is, and the status its colours. */
function filled(cells: HTMLElement[], lines: Cell[][], row: Row): void {
  for (const [at, { kind, text }] of lines.flat().entries()) {
    cells[at].setAttribute("class", kind);
    cells[at].textContent = text;
    if (kind === "status") {
      painted(cells[at], row.state);
    }
  }
}

/** Gives a button the colours of `row`, and what it says, with `lines` on it, and shows where it is drawn as a circle. */
function circled(button: HTMLElement, lines: Cell[][], row: Row): void {
  const wrong = lines.flat().filter(({ kind }) => kind === "error").map(({ text }) => text);
  // On a line of its own each text keeps its writing direction to itself,
  // and the machine is told apart from what a session says.
  const said = [full(row), row.status, ...(row.machine === null ? [] : [row.machine]), ...wrong].join("\n");
  const { fill, letter } = circle(row.colour);
  button.setAttribute("title", said);
  button.setAttribute("aria-label", said);
  button.setAttribute("data-letter", row.letter ?? "");
  button.style.setProperty("--circle", fill);
  button.style.setProperty("--letter", letter);
  button.style.setProperty("--edge", edge(row.colour));
}

/** Says of the row of `session` that it is an option, and whether it is the highlighted one. */
function option({ item, button }: Drawn, session: string, highlighted: string | null): void {
  item.setAttribute("role", "presentation");
  button.setAttribute("role", "option");
  button.setAttribute("id", optionId(session));
  button.setAttribute("aria-selected", `${session === highlighted}`);
}

/** The ID of the option of `session`, by which the search field names it. */
export function optionId(session: string): string {
  return `row-${session}`;
}

/** Draws `row` in the list `host`, in the row `before` if it was drawn already. */
function shown(host: HTMLElement, before: Drawn | undefined, row: Row, choice: Choice): Drawn {
  const { session } = row;
  const { selected, highlighted } = choice;
  const texts = choice.lines(row);
  const drawn = before ?? made(host, session, texts, choice);
  filled(drawn.cells, texts, row);
  circled(drawn.button, texts, row);
  drawn.button.setAttribute("aria-current", `${session === selected}`);
  if (highlighted !== undefined) {
    option(drawn, session, highlighted);
  }
  return drawn;
}

/** Makes the list `host` show `rows` and nothing else. */
export function draw(host: HTMLElement, rows: Row[], choice: Choice): void {
  const before = lists.get(host) ?? new Map<string, Drawn>();
  const left = held(host, before, choice.deleted);
  const drawn = new Map(rows.map((row) => [row.session, shown(host, before.get(row.session), row, choice)]));
  lists.set(host, drawn);
  placed(host, [...drawn.values()].map(({ item }) => item), choice.refuge);
  if (left !== undefined) {
    enter(host, heir([...before.keys()], [...drawn.keys()], left));
  }
}

/** Of the sessions `deleted` the one whose row in the list `host` has the keyboard, if one is `drawn` and has it. */
function held(host: HTMLElement, drawn: Map<string, Drawn>, deleted?: Iterable<string>): string | undefined {
  return deleted && [...deleted].find((session) => drawn.get(session)?.button === host.ownerDocument.activeElement);
}

/** Gives the keyboard to the row of `session` in the list `host`, if it has one. */
export function enter(host: HTMLElement, session: string | null): void {
  lists.get(host)?.get(String(session))?.button.focus();
}

/**
 * Makes `items` the children of `host`, in order. Nothing is moved when they
 * are that already. One that is taken out, even to be put back, loses the
 * keyboard, and the web view would report that the user looks at the session
 * instead. So the others are moved around the one that has it. One that is
 * gone leaves it to `refuge` first, and to no other row.
 */
function placed(host: HTMLElement, items: HTMLElement[], refuge: HTMLElement): void {
  if (items.length === host.children.length && items.every((item, at) => item === host.children[at])) {
    return;
  }
  const focused = host.ownerDocument.activeElement;
  const at = items.findIndex((item) => item.contains(focused));
  if (at >= 0) {
    around(host, items, at);
    return;
  }
  if (host.contains(focused)) {
    refuge.focus();
  }
  host.replaceChildren(...items);
}

/** Makes `items` the children of `host`, in order, and leaves the one `at` where it is. */
function around(host: HTMLElement, items: HTMLElement[], at: number): void {
  const wanted = new Set<Element>(items);
  for (const child of [...host.children]) {
    if (!wanted.has(child)) {
      child.remove();
    }
  }
  items[at].before(...items.slice(0, at));
  items[at].after(...items.slice(at + 1));
}
