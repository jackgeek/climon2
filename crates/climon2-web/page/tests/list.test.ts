// Bun has no document, so these tests give the drawing one that knows only
// what it may use: elements made by name, their text, their children, two
// attributes, a click and the keyboard focus. Setting markup, or anything
// else, throws.
import { expect, test } from "bun:test";
import { draw } from "../src/list";
import { row } from "./row";

class Fake {
  textContent = "";
  children: (Fake | string)[] = [];
  attributes: Record<string, string> = {};
  clicked: (() => void)[] = [];
  /** How often it was given other children. */
  replaced = 0;

  constructor(
    readonly name: string,
    readonly ownerDocument: { createElement(name: string): Fake; activeElement: Fake | null },
  ) {
    Object.seal(this);
  }

  append(...children: (Fake | string)[]) {
    this.children.push(...children);
  }

  replaceChildren(...children: (Fake | string)[]) {
    this.replaced += 1;
    this.children = children;
    // An element that is taken out of a document loses the focus.
    this.ownerDocument.activeElement = null;
  }

  setAttribute(name: string, value: string) {
    this.attributes[name] = value;
  }

  addEventListener(event: string, heard: () => void) {
    expect(event).toBe("click");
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
    createElement: (name: string): Fake => new Fake(name, page),
  };
  const host = new Fake("ul", page);
  const chosen: string[] = [];
  const choose = (session: string) => chosen.push(session);
  const shows = (rows: ReturnType<typeof row>[], selected: string | null = null) =>
    draw(host as unknown as HTMLElement, rows, { selected, choose });
  return { page, host, chosen, shows };
}

test("each row is drawn as the text of its label and its status", () => {
  const { host, shows } = list();
  const markup = "<img src=x onerror=alert(1)>";
  shows([row("1", { title: markup, status: "<b>Idle</b>" }), row("2", { name: "api" })]);
  expect(host.outline()).toEqual([
    "ul",
    ["li", ["button", ["bdi", markup], " ", ["bdi", "<b>Idle</b>"]]],
    ["li", ["button", ["bdi", "api"], " ", ["bdi", "Idle"]]],
  ]);
  shows([]);
  expect(host.outline()).toEqual(["ul"]);
});

test("a click on a row chooses its session, and the selected row says so", () => {
  const { host, chosen, shows } = list();
  shows([row("1"), row("2")], "2");
  const [first, second] = host.buttons();
  expect(first.attributes).toEqual({ type: "button", "aria-current": "false" });
  expect(second.attributes).toEqual({ type: "button", "aria-current": "true" });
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
  const { page, host, shows } = list();
  shows([row("1"), row("2"), row("3")]);
  const [first, second, third] = host.buttons();
  expect(host.replaced).toBe(1);
  second.focus();
  shows([row("1"), row("2", { status: "Working" }), row("3")]);
  expect(host.replaced).toBe(1);
  expect(page.activeElement).toBe(second);
  expect(second.outline()).toEqual(["button", ["bdi", "bash"], " ", ["bdi", "Working"]]);
  // In another order, with a row gone and one that is new, each is still itself.
  shows([row("4"), row("2"), row("1")]);
  expect(host.buttons().slice(1)).toEqual([second, first]);
  expect(host.buttons()[1]).toBe(second);
  expect(page.activeElement).toBe(second);
  // The same number of rows in another order is another list.
  shows([row("2"), row("4"), row("1")]);
  expect(host.buttons()[0]).toBe(second);
  // One that is gone does not come back as it was, and gives no focus back.
  second.focus();
  shows([row("3")]);
  expect(host.buttons()[0]).not.toBe(third);
  expect(page.activeElement).toBeNull();
});
