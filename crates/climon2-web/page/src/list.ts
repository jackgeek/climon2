// Draws the sessions as plain rows. What a session says of itself is text
// from a program, perhaps on another machine: it is only ever set as the
// text of an element, never as markup.
import type { Row } from "./messages";
import { label } from "./rows";

/** Makes the list `host` show `rows` and nothing else. */
export function draw(host: HTMLElement, rows: Row[]): void {
  const text = (value: string) => {
    // Each text keeps its writing direction to itself.
    const element = host.ownerDocument.createElement("bdi");
    element.textContent = value;
    return element;
  };
  const items = rows.map((row) => {
    const item = host.ownerDocument.createElement("li");
    item.append(text(label(row)), " ", text(row.status));
    return item;
  });
  host.replaceChildren(...items);
}
