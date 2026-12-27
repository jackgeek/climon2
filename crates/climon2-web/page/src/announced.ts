// What a screen reader is told that nobody is shown, or that is shown where
// it says nothing by itself (resolution #1141, items 22 to 24): each text is
// said once, when the screen reader is done with what it is saying.
//
// Each has an element of its own in the live region. So two that come in one
// turn of the page are both said, and the same words are said again when
// they are news again. What a session and its machine are called is among
// them, which the page did not write (supplied.ts).

import { plain } from "./supplied";

/** How many texts stay in the region: a screen reader that is read through the page finds the latest there. */
export const MOST = 4;

export class Announced {
  constructor(private readonly region: Pick<HTMLElement, "append" | "children" | "ownerDocument" | "replaceChildren">) {}

  /** Has a screen reader say `text`. */
  says(text: string): void {
    const { region } = this;
    const line = region.ownerDocument.createElement("p");
    plain(line, "announced", text);
    region.append(line);
    if (region.children.length > MOST) {
      region.children[0].remove();
    }
  }

  /** Leaves nothing of it on the page. */
  clear(): void {
    this.region.replaceChildren();
  }
}
