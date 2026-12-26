// Draws the status items of a row: the header's or the strip's. What each
// says is decided in header.ts, and which have room, and how much, in fit.ts.
import { edge } from "./colours";
import { type Entry, fit, need, takes } from "./fit";
import type { Texts } from "./header";
import { painted } from "./list";
import type { Row } from "./messages";
import { plain } from "./supplied";

/** A drawn item: its place in the row, its text in that, and before the label the machine of its session. */
type Drawn = { entry: Entry; box: HTMLElement; text: HTMLElement; machine?: HTMLElement };

/** What is said of the selected session beside its row. */
export type Beside = {
  /** The row of the selected session, if it is listed. */
  row: Row | undefined;
  /** What the mark of the relays says in words, where the row has one. */
  links: string;
};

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
      if (entry.item !== "label") {
        return { entry, box, text };
      }
      // The machine of a relay's session is a chip before its label, which
      // no text of a session looks like, and comes from the web monitor alone.
      const machine = document.createElement("bdi");
      machine.className = "machine";
      box.prepend(machine);
      return { entry, box, text, machine };
    });
    host.replaceChildren(...this.drawn.map(({ box }) => box));
  }

  /** Says `texts` of the selected session, and what else `beside` has of it. */
  draw(texts: Texts, { row, links }: Beside): void {
    for (const { entry, box, text, machine } of this.drawn) {
      const said = texts[entry.item];
      plain(text, "status-item", said);
      if (machine) {
        plain(machine, "status-machine", row?.machine);
      }
      if (entry.item === "links") {
        // The mark is a sign, and says in words what it stands for.
        text.setAttribute("role", "img");
        text.setAttribute("aria-label", links);
        text.title = links;
      }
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
