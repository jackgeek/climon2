// Bun has no document, so these tests give the drawing one that knows only
// what it may use: elements made by name, their text, their children, their
// attributes, their own style, a click and the keyboard focus. Setting markup, or anything
// else, throws.
import { expect, test } from "bun:test";
import { type Choice, draw, enter, roves } from "../src/list";
import type { Row } from "../src/messages";
import { type Cell, lines } from "../src/rows";
import { row } from "./row";

class Fake {
  textContent = "";
  children: (Fake | string)[] = [];
  attributes: Record<string, string> = {};
  /** The properties of its own style. */
  styled: Record<string, string> = {};
  style = {
    setProperty: (name: string, value: string) => {
      this.styled[name] = value;
    },
  };
  clicked: (() => void)[] = [];
  /** How often its children changed. */
  replaced = 0;
  parent: Fake | null = null;

  constructor(
    readonly name: string,
    readonly ownerDocument: {
      createElement(name: string): Fake;
      activeElement: Fake | null;
      /** How often an element that had the focus was taken out. */
      lost: number;
      addEventListener(event: string, heard: () => void): void;
    },
  ) {
    Object.seal(this);
  }

  append(...children: (Fake | string)[]) {
    for (const child of children) {
      if (child instanceof Fake) {
        child.remove();
        child.parent = this;
      }
      this.children.push(child);
    }
  }

  /** Takes it out of its parent. An element that is taken out, even to be put back, loses the focus. */
  remove() {
    if (this.parent === null) {
      return;
    }
    if (this.contains(this.ownerDocument.activeElement)) {
      this.ownerDocument.activeElement = null;
      this.ownerDocument.lost += 1;
    }
    this.parent.children = this.parent.children.filter((child) => child !== this);
    this.parent = null;
  }

  replaceChildren(...children: Fake[]) {
    this.replaced += 1;
    for (const child of [...this.children]) {
      (child as Fake).remove();
    }
    this.append(...children);
  }

  before(...others: Fake[]) {
    this.beside(0, others);
  }

  after(...others: Fake[]) {
    this.beside(1, others);
  }

  /** Puts `others` in front of it, or `past` it. */
  private beside(past: number, others: Fake[]) {
    const parent = this.parent as Fake;
    parent.replaced += 1;
    for (const other of others) {
      other.remove();
      other.parent = parent;
    }
    parent.children.splice(parent.children.indexOf(this) + past, 0, ...others);
  }

  setAttribute(name: string, value: string) {
    this.attributes[name] = value;
  }

  addEventListener(event: string, heard: () => void) {
    // A press is heard of on the list, and a click on what is in it.
    expect(event).toBe(this.name === "ul" ? "pointerdown" : "click");
    this.clicked.push(heard);
  }

  contains(other: Fake | null): boolean {
    return this === other || this.children.some((one) => one instanceof Fake && one.contains(other));
  }

  focus() {
    this.ownerDocument.activeElement = this;
  }

  /** The element as an outline: its name, then its text or its children. */
  outline(): unknown[] {
    const children = this.children.map((child) =>
      typeof child === "string" ? child : child.outline(),
    );
    return [this.name, ...(this.textContent ? [this.textContent] : []), ...children];
  }

  /** The buttons of a list, in order. */
  buttons(): Fake[] {
    return this.children.map((item) => (item as Fake).children[0] as Fake);
  }
}

/** An empty list, and what draws rows in it and notes what the user chose. */
function list() {
  const page = {
    activeElement: null as Fake | null,
    lost: 0,
    createElement: (name: string): Fake => new Fake(name, page),
    heard: {} as Record<string, () => void>,
    addEventListener(event: string, heard: () => void) {
      page.heard[event] = heard;
    },
  };
  const host = new Fake("ul", page);
  const chosen: string[] = [];
  const refuge = new Fake("input", page);
  const choice = {
    choose: (session: string) => chosen.push(session),
    lines: (row: Row): Cell[][] => [
      [{ kind: "name", text: row.title ?? "bash" }, { kind: "status", text: row.status }],
    ],
    refuge: refuge as unknown as HTMLElement,
  };
  const shows = (rows: Row[], selected: string | null = null, rest: Partial<Choice> = {}) =>
    draw(host as unknown as HTMLElement, rows, { selected, ...choice, ...rest });
  return { page, host, chosen, shows, refuge };
}

test("each row is drawn as the text of its cells", () => {
  const { host, shows } = list();
  const markup = "<img src=x onerror=alert(1)>";
  shows([row("1", { title: markup, status: "<b>Idle</b>" }), row("2", { title: "api" })]);
  expect(host.outline()).toEqual([
    "ul",
    ["li", ["button", ["span", ["bdi", markup], " ", ["bdi", "<b>Idle</b>"]]]],
    ["li", ["button", ["span", ["bdi", "api"], " ", ["bdi", "Idle"]]]],
  ]);
  shows([]);
  expect(host.outline()).toEqual(["ul"]);
});

test("a click on a row chooses its session, and the selected row says so", () => {
  const { host, chosen, shows } = list();
  shows([row("1"), row("2")], "2");
  const [first, second] = host.buttons();
  expect(first.attributes).toMatchObject({ type: "button", "aria-current": "false" });
  expect(second.attributes).toMatchObject({ type: "button", "aria-current": "true" });
  second.clicked.forEach((heard) => heard());
  first.clicked.forEach((heard) => heard());
  expect(chosen).toEqual(["2", "1"]);
  shows([row("1"), row("2")], "1");
  expect(first.attributes["aria-current"]).toBe("true");
  expect(second.attributes["aria-current"]).toBe("false");
  // Its row was drawn again, and still chooses once.
  first.clicked.forEach((heard) => heard());
  expect(chosen).toEqual(["2", "1", "1"]);
});

test("news about a row changes it in place, so a click and the focus outlive it", () => {
  const { page, host, shows, refuge } = list();
  shows([row("1"), row("2"), row("3")]);
  const [first, second, third] = host.buttons();
  expect(host.replaced).toBe(1);
  second.focus();
  shows([row("1"), row("2", { status: "Working" }), row("3")]);
  expect(host.replaced).toBe(1);
  expect(page.activeElement).toBe(second);
  expect(second.outline()).toEqual(["button", ["span", ["bdi", "bash"], " ", ["bdi", "Working"]]]);
  // In another order, with a row gone and one that is new, each is still itself.
  shows([row("4"), row("2"), row("1")]);
  expect(host.buttons().slice(1)).toEqual([second, first]);
  expect(host.buttons()[1]).toBe(second);
  expect(page.activeElement).toBe(second);
  // The same number of rows in another order is another list.
  shows([row("2"), row("4"), row("1")]);
  expect(host.buttons()[0]).toBe(second);
  // One that is gone does not come back as it was. No other row gets its focus.
  second.focus();
  shows([row("3")]);
  expect(host.buttons()[0]).not.toBe(third);
  expect(page.activeElement).toBe(refuge);
  // The keyboard is not taken from where it is besides.
  page.activeElement = null;
  shows([]);
  expect(page.activeElement).toBeNull();
});

test("#2452: while a row is pressed the rows keep their places, and are changed where they are", () => {
  const { page, host, shows } = list();
  shows([row("1"), row("2")]);
  const [first, second] = host.buttons();
  const [press] = host.clicked;
  press();
  shows([row("2"), row("3"), row("1", { status: "Idle" })]);
  expect(host.buttons()).toEqual([first, second]);
  expect(JSON.stringify(first.outline())).toContain("Idle");
  page.heard.click();
  expect(host.buttons()).toHaveLength(3);
  expect(host.buttons()[0]).toBe(second);
  expect(host.buttons()[2]).toBe(first);
  // The list hears of a press once, however often it is drawn.
  expect(host.clicked).toEqual([press]);

  // Nothing of a session stays in a list with none, nor comes back into it.
  press();
  shows([row("1")]);
  shows([]);
  expect(host.children).toEqual([]);
  page.heard.click();
  expect(host.children).toEqual([]);
});

test("#2211: the keyboard goes from the row of a session that the user deleted to the row at its place", () => {
  const { page, host, shows, refuge } = list();
  const deleted = new Set(["2", "3"]);
  shows([row("1"), row("2"), row("3")]);
  host.buttons()[1].focus();
  shows([row("1"), row("4"), row("3")], null, { deleted });
  expect(page.activeElement).toBe(host.buttons()[1]);
  // It stays on a row that is there, and what another user deleted leaves it to no row.
  shows([row("4"), row("3")], null, { deleted });
  expect(page.activeElement).toBe(host.buttons()[0]);
  shows([row("3")], null, { deleted });
  expect(page.activeElement).toBe(refuge);
  // The keyboard is not brought to a list that has it not, nor to one without rows.
  shows([row("1")], null, { deleted });
  expect(page.activeElement).toBe(refuge);
  shows([row("1"), row("2")]);
  host.buttons()[1].focus();
  shows([], null, { deleted });
  expect(page.activeElement).toBe(refuge);
});

test("#2211: a row says what is wrong with its session, for as long as something is", () => {
  const { host, shows } = list();
  const wrong = (error: string | null) => ({ lines: (one: Row) => lines(one, error) });
  const named = row("1", { name: "api", title: "vim", machine: "laptop" });
  const cell = () => (host.buttons()[0].children[2] as Fake).children[0] as Fake;
  shows([named], null, wrong(null));
  expect([cell().attributes.class, cell().textContent]).toEqual(["title", "vim"]);
  expect(cell().attributes["data-plain"]).toBe("sessions-row");
  shows([named], null, wrong("Connection lost"));
  expect([cell().attributes.class, cell().textContent]).toEqual(["error", "Connection lost"]);
  expect(host.buttons()[0].attributes["aria-label"]).toBe("api\nIdle\nConnection lost\nlaptop\nvim");
  expect(host.buttons()[0].attributes.title).toBe("api • vim\nIdle\nlaptop\nConnection lost");
  shows([named], null, wrong(null));
  expect([cell().attributes.class, cell().textContent]).toEqual(["title", "vim"]);
  expect(host.buttons()[0].attributes.title).toBe("api • vim\nIdle\nlaptop");
  expect(host.buttons()[0].attributes["aria-label"]).toBe("api\nIdle\nvim\nlaptop");
  // Each text is said, also where two are the same.
  shows([row("1", { title: "Idle" })], null, wrong(null));
  expect(host.buttons()[0].attributes["aria-label"]).toBe("Idle\nIdle");
  shows([row("1", { title: "Idle" })], null, wrong("Connection lost"));
  expect(host.buttons()[0].attributes["aria-label"]).toBe("Idle\nIdle\nConnection lost");
});

test("a row is a circle too: its colour, its letter, and what it stands for in full", () => {
  const { host, shows } = list();
  const named = { name: "api", title: "vim", colour: "bright-black" };
  shows([row("b/1", { ...named, letter: "N", status: "Needs attention" })]);
  const [button] = host.buttons();
  expect(button.attributes).toEqual({
    type: "button",
    "data-session": "b/1",
    "data-letter": "N",
    // What it says is the text of a session and of its machine, in a place of the page's list (WTERM-03).
    "data-plain-said": "sessions-row-said",
    title: "api • vim\nNeeds attention",
    // What this row shows, in its order: who speaks to the computer says what they see.
    "aria-label": "vim\nNeeds attention",
    "aria-current": "false",
  });
  expect(button.styled).toEqual({ "--circle": "#5c6370", "--letter": "white", "--edge": "#969dab" });
  // News changes the circle in place.
  shows([row("b/1", { colour: "bright-white", letter: null })]);
  expect(button.attributes).toMatchObject({ "data-letter": "", title: "bash\nIdle" });
  expect(button.styled).toEqual({ "--circle": "#ffffff", "--letter": "black", "--edge": "#ffffff" });
  // One without a colour has no edge.
  shows([row("b/1", { machine: "laptop" })]);
  expect(button.styled).toMatchObject({ "--circle": "#5c6370", "--edge": "" });
  // The machine is a line of its own, which no text of a session can make.
  expect(button.attributes).toMatchObject({ title: "bash\nIdle\nlaptop" });
});

test("a row can be of several lines, and each text says what it is", () => {
  const { host, shows } = list();
  shows([row("1", { name: "api", title: "vim", machine: "laptop" })], null, { lines });
  const [button] = host.buttons();
  expect(button.outline()).toEqual([
    "button",
    ["span", ["bdi", "api"], " ", ["bdi", "Idle"]],
    " ",
    ["span", ["bdi", "vim"], " ", ["bdi", "laptop"]],
  ]);
  const parts = ({ children }: Fake) => children.filter((part) => part instanceof Fake);
  const cells = parts(button).flatMap(parts);
  expect(cells.map(({ attributes }) => attributes.class)).toEqual(["name", "status", "title", "machine"]);
  // The status is a pill in its colours, in place too.
  expect(cells.map(({ styled }) => Object.keys(styled).length)).toEqual([0, 2, 0, 0]);
  expect(cells[1].styled).toEqual({ color: "#c8ccd6", background: "#1c1f26" });
  shows([row("1", { state: "running", status: "Running" })], null, { lines });
  expect(cells[1].styled).toEqual({ color: "#a6d3a0", background: "#223d27" });
  expect(button.outline()).toEqual([
    "button",
    ["span", ["bdi", "bash"], " ", ["bdi", "Running"]],
    " ",
    ["span", ["bdi"], " ", ["bdi"]],
  ]);
});

test("in a list that is searched each row is an option, and the highlighted one says so", () => {
  const { host, shows } = list();
  shows([row("a/1"), row("2")], "2", { highlighted: "a/1" });
  const [first, second] = host.buttons();
  expect((host.children[0] as Fake).attributes).toEqual({ role: "presentation" });
  expect(first.attributes).toMatchObject({ role: "option", id: "row-a/1", "aria-selected": "true" });
  expect(second.attributes).toMatchObject({ "aria-selected": "false", "aria-current": "true" });
  shows([row("a/1"), row("2")], "2", { highlighted: null });
  expect(first.attributes["aria-selected"]).toBe("false");
  // In a list that is not, they are buttons.
  const other = list();
  other.shows([row("1")]);
  expect((other.host.children[0] as Fake).attributes).toEqual({});
  for (const name of ["role", "id", "aria-selected"]) {
    expect(other.host.buttons()[0].attributes).not.toHaveProperty(name);
  }
});

test("the keyboard goes to the row of a session, and nowhere without one", () => {
  const { page, host, shows } = list();
  const element = host as unknown as HTMLElement;
  enter(element, "1");
  shows([row("1"), row("2")]);
  enter(element, "2");
  expect(page.activeElement).toBe(host.buttons()[1]);
  enter(element, "3");
  enter(element, null);
  expect(page.activeElement).toBe(host.buttons()[1]);
});

test("the row with the keyboard never loses it for a moment, wherever it moves", () => {
  const orders = ["2 1 3 4", "1 3 4 2", "4 3 2 1", "5 2 6", "2", "3 1 2 4", "1 2"];
  const { page, host, shows } = list();
  shows([row("1"), row("2"), row("3"), row("4")]);
  const second = host.buttons()[1];
  second.focus();
  for (const order of orders) {
    const sessions = order.split(" ");
    shows(sessions.map((session, at) => row(session, { order: at })));
    expect(host.buttons().map((button) => button.attributes["data-session"])).toEqual(sessions);
    expect(page.activeElement).toBe(second);
  }
  // The refuge has it before the row is gone.
  shows([row("1")]);
  expect(host.buttons()).toHaveLength(1);
  expect(page.lost).toBe(0);
});

test("WANN-08: a row can have a button for more beside it, which names its session and chooses nothing", () => {
  const asked: string[] = [];
  const { host, shows, chosen } = list();
  const choice = { more: (session: string) => asked.push(session), highlighted: null };
  shows([row("1", { name: "api", title: "vim" })], null, choice);
  const [item] = host.children as Fake[];
  const [button, cell] = item.children as Fake[];
  const more = cell.children[0] as Fake;
  expect(cell.outline()).toEqual(["span", ["button", "⋯"]]);
  // A listbox may hold no button: in a grid each is a cell of its row.
  expect([item, button, cell].map(({ attributes }) => attributes.role)).toEqual(["row", "gridcell", "gridcell"]);
  expect(more.attributes).toEqual({
    type: "button",
    class: "more",
    title: "Edit annotations",
    "aria-label": "Edit annotations\napi • vim",
    "data-plain-said": "sessions-row-said",
  });
  more.clicked.forEach((heard) => heard());
  expect([asked, chosen]).toEqual([["1"], []]);
  // The row's session has another name, and the button says so.
  shows([row("1", { name: "db", title: "vim" })], null, choice);
  expect((host.children[0] as Fake).children[1]).toBe(cell);
  expect(more.attributes["aria-label"]).toBe("Edit annotations\ndb • vim");
});

test("WACC-02: the rows are one stop of Tab: the one with the keyboard, else the selected one, else the first", () => {
  const { page, host, shows } = list();
  const element = host as unknown as HTMLElement;
  const stops = () => host.buttons().map(({ attributes }) => attributes.tabindex);
  roves(element, "1");
  expect(host.buttons()).toEqual([]);
  shows([row("1"), row("2"), row("3")]);
  roves(element, "2");
  expect(stops()).toEqual(["-1", "0", "-1"]);
  host.buttons()[2].focus();
  roves(element, "2");
  expect(stops()).toEqual(["-1", "-1", "0"]);
  page.activeElement = null;
  for (const session of ["4", null]) {
    roves(element, session);
    expect(stops()).toEqual(["0", "-1", "-1"]);
  }
});
