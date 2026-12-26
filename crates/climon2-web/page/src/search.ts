// The search of a list, as the monitor library has it
// (crates/climon2-monitor/src/search.rs): what a query finds, what a row of
// the sessions list is searched by, and what a paste puts in the field. The
// library generates cases that this file is tested against. Nothing here
// ranks: the sessions list never does, and what a query finds in a command's
// name is asked with the same `matches`.
import { full } from "./rows";
import type { Row } from "./messages";

/** The most bytes of a query, as UTF-8: the default of the monitor's `ui.search_bytes`. */
export const LIMIT = 4096;

/** What a relay may be called that is no machine's name to the library's search. */
const LOCAL = "local";

/** The text that a search of the sessions list looks at: `status machine: name • title`. */
export function text(row: Row): string {
  const machine = row.machine === null || row.machine === LOCAL ? "" : `${row.machine}: `;
  return `${row.status} ${machine}${full(row)}`;
}

/** Whether each character of `query` is in `text`, in order, whatever its case. */
export function matches(query: string, text: string): boolean {
  const wanted = [...query.toLowerCase()];
  let found = 0;
  for (const character of text.toLowerCase()) {
    if (character === wanted[found]) {
      found += 1;
    }
  }
  return found === wanted.length;
}

/** A pasted text as one line: each line break and tab is a space, and no other control character stays. */
export function line(pasted: string): string {
  return pasted.replace(/\r\n|[\r\n\t]/g, " ").replace(/\p{Cc}/gu, "");
}

/** The field a query is typed into, as far as it is read and changed here. */
export type Field = {
  value: string;
  readonly selectionStart: number | null;
  readonly selectionEnd: number | null;
  setSelectionRange(start: number, end: number): void;
};

/** The query in a field. An edit that would make it longer than its limit is refused whole. */
export class Query {
  /** The query, without an edit that was refused. */
  text = "";
  /** Whether the latest edit was refused. */
  refused = false;

  constructor(
    private readonly field: Field,
    private readonly limit = LIMIT,
  ) {}

  /** The browser changed what the field holds. */
  changed(): void {
    const { value, selectionEnd } = this.field;
    this.sets(value, Number(selectionEnd));
  }

  /** The user pastes `pasted`. The browser is not to do it: it would join the lines. */
  pastes(pasted: string): void {
    const { value, selectionStart, selectionEnd } = this.field;
    const before = value.slice(0, Number(selectionStart)) + line(pasted);
    this.sets(before + value.slice(Number(selectionEnd)), before.length);
  }

  /** Forgets the query. */
  clear(): void {
    this.sets("", 0);
  }

  /** The field is to hold `text`, with the cursor `at`, or what it held if that does not fit. */
  private sets(text: string, at: number): void {
    this.refused = new TextEncoder().encode(text).length > this.limit;
    const cursor = this.refused ? at - (text.length - this.text.length) : at;
    this.text = this.refused ? this.text : text;
    if (this.field.value !== this.text) {
      this.field.value = this.text;
      this.field.setSelectionRange(cursor, cursor);
    }
  }
}
