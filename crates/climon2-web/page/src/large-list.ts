// Draws the searchable sessions list, a panel of both layouts, and brings what
// the user does in it to the parts that decide: the search field to search.ts, and which rows are listed
// and which one is highlighted to browsing.ts. The keyboard stays in the
// field while the arrow and page keys move the highlight. The list keeps its
// search and its highlight for as long as its sheet is open, whichever tab
// shows and whatever the layout, and nothing after.
import { Browsing, step } from "./browsing";
import { deletes } from "./delete";
import { draw, optionId } from "./list";
import type { Row } from "./messages";
import { columns, lines } from "./rows";
import { LIMIT, Query } from "./search";
import { isTaken } from "./typing";
import { plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the list asks of the view. */
export type Around = {
  /** The user chose `session`. */
  choose(session: string): void;
  /** The user asks to delete `session`. */
  remove(session: string): void;
  /** The user asks what else can be done with `session`. */
  more(session: string): void;
  /** What is wrong with the session of `row`, if something is. */
  wrong(row: Row): string | null;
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
  /** What is said of the sessions that the rows lack. */
  private lacks = "";
  /** Whether its rows are those of the phone layout, of two lines as in the sidebar. */
  private compact = false;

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
    element("pane-sessions").addEventListener("keydown", (event) => this.key(event), { signal });
    // A row that is reached with Tab is highlighted, by either of its buttons.
    this.host.addEventListener(
      "focusin",
      ({ target }) => {
        const row = (target as Element).closest("li")?.querySelector<HTMLElement>("[data-session]");
        this.browsing.point(String(row?.dataset.session));
        this.shows();
      },
      { signal },
    );
  }

  /** The session of the highlighted row, if one is. */
  get highlighted(): string | null {
    return this.browsing.highlighted;
  }

  /** The list opens with `rows`, and with no search. */
  open(rows: Row[], selected: string | null): void {
    this.selected = selected;
    this.query.clear();
    this.browsing.open(rows, selected);
    this.shows(true);
  }

  /**
   * The sessions are `rows` now, of which `selected` is selected, and `lacks`
   * says what they lack. The user deleted those of `deleted`, which are gone.
   */
  told(rows: Row[], selected: string | null, lacks: string, deleted: ReadonlySet<string>): void {
    this.selected = selected;
    this.lacks = lacks;
    this.browsing.told(rows, deleted);
    this.shows();
  }

  /** Its rows are to be `compact` or not. The search and the highlight stay as they are. */
  arranged(compact: boolean): void {
    if (compact !== this.compact) {
      this.compact = compact;
      this.host.classList.toggle("compact", compact);
      // Its rows have a second button then, which a listbox may not hold.
      const role = compact ? "grid" : "listbox";
      this.host.setAttribute("role", role);
      this.field.setAttribute("aria-haspopup", role);
      // A row of the other kind has other parts, so each is made anew.
      this.draws([]);
      this.shows(true);
    }
  }

  /** The list is closed, and discards what it holds. */
  close(): void {
    this.selected = null;
    this.lacks = "";
    this.query.clear();
    this.browsing.close();
    this.shows();
  }

  /** Draws the list as it is now, scrolled to the highlighted row if the user has `moved` it. */
  private shows(moved = false): void {
    const { browsing, field, host, query } = this;
    const { listed, highlighted } = browsing;
    this.draws(listed);
    field.setAttribute("aria-activedescendant", highlighted === null ? "" : optionId(highlighted));
    const none = query.text !== "" && listed.length === 0;
    element("search-said").textContent = query.refused
      ? `Search is limited to ${LIMIT} bytes`
      : none
        ? "No session matches"
        : this.lacks;
    const row = listed.find(({ session }) => session === highlighted);
    element("annotations").hidden = !row;
    plain(element("annotated-name"), "annotated", row ? (row.name ?? "Unnamed") : "");
    element("annotated-colour").textContent = row ? (row.colour ?? "none") : "";
    plain(element("annotated-note"), "annotated", row ? (row.note ?? "No note") : "");
    if (moved) {
      host.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    }
  }

  private draws(rows: Row[]): void {
    const { browsing, compact, field, host, selected } = this;
    draw(host, rows, {
      selected,
      highlighted: browsing.highlighted,
      choose: (session) => this.around.choose(session),
      // In the wide layout the header says what is wrong.
      lines: compact ? (row) => lines(row, this.around.wrong(row)) : columns,
      refuge: field,
      more: compact ? (session) => this.around.more(session) : undefined,
    });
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
    } else if (deletes(event, event.target === this.field ? this.field : undefined)) {
      event.preventDefault();
      if (this.browsing.highlighted !== null) {
        this.around.remove(this.browsing.highlighted);
      }
    } else if (event.key === "Enter" && event.target === this.field) {
      event.preventDefault();
      if (this.browsing.highlighted !== null) {
        this.around.choose(this.browsing.highlighted);
      }
    }
  }
}
