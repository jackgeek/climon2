// Draws the sessions as rows, each a button that chooses its session. The
// sidebar and the large list each have their own. In a collapsed sidebar the
// stylesheet draws the same button as a circle. A row of the large list is an
// option: the keyboard stays in the search field, which names the highlighted
// one.
// What a session says of itself is text from a program, perhaps on another
// machine: it is only ever set as the text of an element, never as markup.
//
// A row that is drawn already is changed in place, so that a click or the
// keyboard focus on it outlives the news about it. While something in a list
// is pressed its rows keep their places, for the same reason (pressed.ts).
import { heir } from "./browsing";
import { circle, edge, pill } from "./colours";
import type { Row } from "./messages";
import { Pressed } from "./pressed";
import { type Cell, full } from "./rows";
import { labelled, plain } from "./supplied";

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
  /** The user asks what else can be done with `session`: each new row has the button `⋯` for that beside it. */
  more?: (session: string) => void;
};

/** The parts of a drawn row. */
type Drawn = { item: HTMLElement; button: HTMLElement; cells: HTMLElement[]; more?: HTMLElement };

/** Each list's rows that are drawn, by their sessions. */
const lists = new WeakMap<HTMLElement, Map<string, Drawn>>();
/** Whether something in each list is pressed. */
const presses = new WeakMap<HTMLElement, Pressed>();

/** `parts` with a blank between any two, which parts them for who hears the text. */
function spaced(parts: HTMLElement[]): (HTMLElement | string)[] {
  return parts.flatMap((part, at) => (at === 0 ? [part] : [" ", part]));
}

/** Gives `element` the attributes `says`. */
function given(element: HTMLElement, says: Record<string, string>): void {
  for (const [name, value] of Object.entries(says)) {
    element.setAttribute(name, value);
  }
}

/**
 * The button beside a row for what else can be done with its session, which
 * `asks` hears of. A listbox may hold no button, so a list that has them is a
 * grid, of which each is in a cell of its own (see `option`).
 */
function more(host: HTMLElement, asks: () => void): { cell: HTMLElement; button: HTMLElement } {
  const cell = host.ownerDocument.createElement("span");
  const button = host.ownerDocument.createElement("button");
  given(cell, { role: "gridcell" });
  given(button, { type: "button", class: "more", title: "Edit annotations" });
  button.textContent = "⋯";
  button.addEventListener("click", asks);
  cell.append(button);
  return { cell, button };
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
  item.append(button);
  const { more: asks } = choice;
  if (!asks) {
    return { item, button, cells };
  }
  const beside = more(host, () => asks(session));
  item.append(beside.cell);
  return { item, button, cells, more: beside.button };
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
    plain(cells[at], "sessions-row", text);
    if (kind === "status") {
      painted(cells[at], row.state);
    }
  }
}

/**
 * What assistive technology calls the button of `row`: the texts of its
 * `lines` as they are read there, so that who speaks to the computer can say
 * what they see, and a title that has no room there after them.
 */
function called(lines: Cell[][], { title }: Row): string {
  const texts = lines.flat().map(({ text }) => text);
  return [...texts, new Set<string | null>(texts).has(title) ? "" : title].filter(Boolean).join("\n");
}

/** Gives a button the colours of `row`, and what it says, with `lines` on it, and shows where it is drawn as a circle. */
function circled(button: HTMLElement, lines: Cell[][], row: Row): void {
  const wrong = lines.flat().filter(({ kind }) => kind === "error").map(({ text }) => text);
  // On a line of its own each text keeps its writing direction to itself,
  // and the machine is told apart from what a session says.
  const title = [full(row), row.status, ...(row.machine === null ? [] : [row.machine]), ...wrong].join("\n");
  const { fill, letter } = circle(row.colour);
  const says = { title, "aria-label": called(lines, row) };
  for (const attribute of ["title", "aria-label"] as const) {
    labelled(button, "sessions-row-said", says[attribute], attribute);
  }
  button.setAttribute("data-letter", row.letter ?? "");
  button.style.setProperty("--circle", fill);
  button.style.setProperty("--letter", letter);
  button.style.setProperty("--edge", edge(row.colour));
}

/** Says of the row of `session` that it is an option, or in a grid the first cell of a row, and whether it is the highlighted one. */
function option({ item, button, more }: Drawn, session: string, highlighted: string | null): void {
  item.setAttribute("role", more ? "row" : "presentation");
  button.setAttribute("role", more ? "gridcell" : "option");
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
  // On a line of its own what a session says keeps its writing direction to itself.
  if (drawn.more) {
    labelled(drawn.more, "sessions-row-said", `Edit annotations\n${full(row)}`, "aria-label");
  }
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
  const places = () => placed(host, [...drawn.values()].map(({ item }) => item), choice.refuge);
  const pressed = presses.get(host) ?? new Pressed(host);
  presses.set(host, pressed);
  pressed.moves(places);
  if (rows.length === 0) {
    // Nothing of a session stays where none is listed, pressed or not. The end
    // of a press then brings back none of the rows that waited.
    places();
  }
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

/** Of the rows `drawn` the one that Tab goes to: the row that has the keyboard, or else that of `session`, or else the first. */
function stop(host: HTMLElement, drawn: Map<string, Drawn>, session: string | null): HTMLElement | undefined {
  const buttons = [...drawn.values()].map(({ button }) => button);
  return buttons.find((button) => button === host.ownerDocument.activeElement) ?? drawn.get(String(session))?.button ?? buttons[0];
}

/** Makes the rows of the list `host`, of which that of `session` is selected, one stop of Tab. The arrow keys go from row to row. */
export function roves(host: HTMLElement, session: string | null): void {
  const drawn = lists.get(host) ?? new Map<string, Drawn>();
  const at = stop(host, drawn, session);
  for (const { button } of drawn.values()) {
    button.setAttribute("tabindex", button === at ? "0" : "-1");
  }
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
