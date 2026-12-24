// Draws the large sessions list and brings what the user does in it to the
// parts that decide: the search field to search.ts, and which rows are listed
// and which one is highlighted to browsing.ts. The keyboard stays in the
// field while the arrow and page keys move the highlight. The list keeps its
// search and its highlight for as long as it is open, and nothing after.
import { Browsing, step } from "./browsing";
import { draw, optionId } from "./list";
import type { Row } from "./messages";
import { columns } from "./rows";
import { LIMIT, Query } from "./search";
import { isTaken } from "./typing";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the list asks of the view. */
export type Around = {
  /** The user chose `session`. */
  choose(session: string): void;
  /** The user closes the list. */
  close(): void;
};

/** How many rows of the list `host` are in sight at once, one at least. */
export function inSight(host: HTMLElement): number {
  const height = host.querySelector("li")?.getBoundingClientRect().height ?? 0;
  return height > 0 ? Math.max(1, Math.floor(host.clientHeight / height)) : 1;
}

export class LargeList {
  private readonly field = element("search") as HTMLInputElement;
  private readonly host = element("list-rows");
  private readonly browsing = new Browsing();
  private readonly query = new Query(this.field);
  private selected: string | null = null;

  constructor(
    private readonly around: Around,
    signal: AbortSignal,
  ) {
    const { field, query } = this;
    const searches = () => {
      this.browsing.search(query.text);
      this.shows(true);
    };
    field.addEventListener(
      "input",
      () => {
        query.changed();
        searches();
      },
      { signal },
    );
    field.addEventListener(
      "paste",
      (event) => {
        event.preventDefault();
        query.pastes(event.clipboardData?.getData("text/plain") ?? "");
        searches();
      },
      { signal },
    );
    element("list").addEventListener("keydown", (event) => this.key(event), { signal });
    // A row that is reached with Tab is highlighted.
    this.host.addEventListener(
      "focusin",
      ({ target }) => {
        this.browsing.point(String((target as HTMLElement).dataset.session));
        this.shows();
      },
      { signal },
    );
  }

  /** The list opens with `rows`, with the keyboard in its search. */
  open(rows: Row[], selected: string | null): void {
    this.selected = selected;
    this.query.clear();
    this.browsing.open(rows, selected);
    this.shows(true);
    this.field.focus();
  }

  /** The sessions are `rows` now, of which `selected` is selected. */
  told(rows: Row[], selected: string | null): void {
    this.selected = selected;
    this.browsing.told(rows);
    this.shows();
  }

  /** The list is closed, and discards what it holds. */
  close(): void {
    this.selected = null;
    this.query.clear();
    this.browsing.close();
    this.shows();
  }

  /** Draws the list as it is now, scrolled to the highlighted row if the user has `moved` it. */
  private shows(moved = false): void {
    const { browsing, field, host, query, selected } = this;
    const { listed, highlighted } = browsing;
    draw(host, listed, {
      selected,
      highlighted,
      choose: (session) => this.around.choose(session),
      lines: columns,
      refuge: field,
    });
    field.setAttribute("aria-activedescendant", highlighted === null ? "" : optionId(highlighted));
    const none = query.text !== "" && listed.length === 0;
    element("search-said").textContent = query.refused
      ? `Search is limited to ${LIMIT} bytes`
      : none
        ? "No session matches"
        : "";
    const row = listed.find(({ session }) => session === highlighted);
    element("annotations").hidden = !row;
    element("annotated-name").textContent = row ? (row.name ?? "Unnamed") : "";
    element("annotated-colour").textContent = row ? (row.colour ?? "none") : "";
    element("annotated-note").textContent = row ? (row.note ?? "No note") : "";
    if (moved) {
      host.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    }
  }

  private key(event: KeyboardEvent): void {
    if (isTaken(event)) {
      return;
    }
    const by = step(event, inSight(this.host));
    if (by !== undefined) {
      event.preventDefault();
      this.browsing.move(by);
      this.shows(true);
      this.field.focus();
    } else if (event.key === "Escape") {
      this.around.close();
    } else if (event.key === "Enter" && event.target === this.field) {
      event.preventDefault();
      if (this.browsing.highlighted !== null) {
        this.around.choose(this.browsing.highlighted);
      }
    }
  }
}
