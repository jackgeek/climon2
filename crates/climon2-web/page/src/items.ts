// Draws the status items of a row: the header's or the strip's. What each
// says is decided in header.ts, and which have room, and how much, in fit.ts.
import { edge } from "./colours";
import { type Entry, fit, need, takes } from "./fit";
import type { Texts } from "./header";
import { painted } from "./list";
import type { Row } from "./messages";

/** A drawn item: its place in the row, and its text in that. */
type Drawn = { entry: Entry; box: HTMLElement; text: HTMLElement };

export class Items {
  private readonly drawn: Drawn[];

  /** Makes `host` a row of the items `entries`, in their order. The ID of each is its name after `prefix`. */
  constructor(
    private readonly host: HTMLElement,
    prefix: string,
    entries: Entry[],
  ) {
    this.drawn = entries.map((entry) => {
      const box = document.createElement("div");
      // Each text keeps its writing direction to itself, and is cut at its end.
      const text = document.createElement("bdi");
      box.id = `${prefix}${entry.item}`;
      text.className = entry.item;
      box.append(text);
      return { entry, box, text };
    });
    host.replaceChildren(...this.drawn.map(({ box }) => box));
  }

  /** Says `texts` of the selected session, which is that of `row` if it is listed. */
  draw(texts: Texts, row: Row | undefined): void {
    for (const { entry, box, text } of this.drawn) {
      const said = texts[entry.item];
      text.textContent = said;
      box.hidden = !takes(entry, said);
      // As wide as its text, until it is measured.
      box.style.width = "";
      if (entry.item === "label") {
        text.style.color = edge(row?.colour ?? null);
      } else if (entry.item === "status" && row) {
        painted(text, row.state);
      }
    }
    const there = this.drawn.filter(({ box }) => !box.hidden);
    const room = Math.floor(this.host.getBoundingClientRect().width);
    const needs = there.map(({ entry, box }) =>
      need(entry, Math.ceil(box.getBoundingClientRect().width), room),
    );
    const widths = fit(needs, room, Number.parseFloat(getComputedStyle(this.host).columnGap));
    for (const [at, { box }] of there.entries()) {
      box.hidden = at >= widths.length;
      box.style.width = `${widths[at] ?? 0}px`;
    }
  }
}
