// Bun has no document, so these tests give the drawing one that knows only
// what it may use: elements made by name, their text and their children.
// Setting markup, or anything else, throws.
import { expect, test } from "bun:test";
import { draw } from "../src/list";
import { row } from "./row";

class Fake {
  textContent = "";
  children: (Fake | string)[] = [];
  readonly ownerDocument = { createElement: (name: string) => new Fake(name) };

  constructor(readonly name: string) {
    Object.seal(this);
  }

  append(...children: (Fake | string)[]) {
    this.children.push(...children);
  }

  replaceChildren(...children: (Fake | string)[]) {
    this.children = children;
  }

  /** The element as an outline: its name, then its text or its children. */
  outline(): unknown[] {
    const children = this.children.map((child) =>
      typeof child === "string" ? child : child.outline(),
    );
    return [this.name, ...(this.textContent ? [this.textContent] : []), ...children];
  }
}

test("each row is drawn as the text of its label and its status", () => {
  const host = new Fake("ul");
  const markup = "<img src=x onerror=alert(1)>";
  const rows = [row("1", { title: markup, status: "<b>Idle</b>" }), row("2", { name: "api" })];
  draw(host as unknown as HTMLElement, rows);
  expect(host.outline()).toEqual([
    "ul",
    ["li", ["bdi", markup], " ", ["bdi", "<b>Idle</b>"]],
    ["li", ["bdi", "api"], " ", ["bdi", "Idle"]],
  ]);
  draw(host as unknown as HTMLElement, []);
  expect(host.outline()).toEqual(["ul"]);
});
