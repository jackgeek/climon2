// What the composer holds (resolution #241, "Composer"; WUI-11 and WLOSS-04
// of the web monitor acceptance documents): the text that the user is
// writing, and what they inserted before it. compose-panel.ts draws it.
//
// All of it is the user's own text. It is in the page's memory alone: it is
// never kept in the browser's storage, and never sent but by Insert
// (resolution #1136, item 11). It outlives a lost connection, also one that
// empties the page (resolution #1015, item 10), and so stands beside the
// parts of the web view and not among them (web-view.ts).
//
// The draft is the page's: a text begun in one session can be inserted into
// another. What was inserted is remembered for each session, by its session
// reference alone.

/** How many of its newest inserts a session has. climon 1 kept as many. */
const MOST = 50;

/** An earlier insert, and what the user has made of it since in the field. */
type Recalled = { readonly inserted: string; text: string };

/** The earlier inserts of one session, the oldest first, and how many of them back the user is from the draft. */
type Earlier = { recalled: Recalled[]; back: number };

/** The earlier inserts of a session that has none. */
const none = (): Earlier => ({ recalled: [], back: 0 });

/** `text` without the line ends after it: each would be an Enter. */
function unended(text: string): string {
  let end = text.length;
  while (/[\r\n]/.test(text.charAt(end - 1))) {
    end -= 1;
  }
  return text.slice(0, end);
}

export class Composer {
  private draft = "";
  /** By session reference. With no session, null, nothing is ever inserted. */
  private readonly sessions = new Map<string | null, Earlier>();
  /** The earlier inserts of the session that the page shows. */
  private earlier = none();

  /** The page shows `session`, or none. */
  shows(session: string | null): void {
    this.earlier = this.sessions.get(session) ?? none();
    this.sessions.set(session, this.earlier);
  }

  /** The earlier insert that is in the field, unless that has the draft. */
  private get recalled(): Recalled | undefined {
    const { recalled, back } = this.earlier;
    return recalled[recalled.length - back];
  }

  /** What is in the field. */
  get text(): string {
    return this.recalled?.text ?? this.draft;
  }

  /** The field holds `text` now. An earlier insert that is changed leaves the draft as it is. */
  writes(text: string): void {
    if (this.recalled) {
      this.recalled.text = text;
    } else {
      this.draft = text;
    }
  }

  /** Whether there is a text `by` steps back, or forward if negative. */
  leads(by: 1 | -1): boolean {
    const back = this.earlier.back + by;
    return back >= 0 && back <= this.earlier.recalled.length;
  }

  /** Has the text in the field that is `by` steps back, or forward if negative, where there is one. The draft comes after the newest insert. */
  moves(by: 1 | -1): void {
    if (this.leads(by)) {
      this.earlier.back += by;
    }
  }

  /**
   * The user inserts what is in the field. Returns what is to be pasted
   * into the session, which can be nothing. Where the session `takes` it
   * not, everything stays, and nothing is returned.
   */
  inserts(takes: (text: string) => boolean): string | undefined {
    const text = unended(this.text);
    if (text !== "" && !takes(text)) {
      return undefined;
    }
    this.writes(this.recalled?.inserted ?? "");
    this.remembers(text);
    return text;
  }

  /** `text` was inserted into the session, and is the newest that was. */
  private remembers(text: string): void {
    const { earlier } = this;
    const others = earlier.recalled.filter(({ inserted }) => inserted !== text);
    earlier.recalled = (text === "" ? others : [...others, { inserted: text, text }]).slice(-MOST);
    earlier.back = 0;
  }

  /**
   * What the user wrote and has not inserted: the draft, and each earlier
   * insert that they changed since, of any session. Line ends alone are
   * nothing to insert.
   */
  get held(): string[] {
    const recalled = [...this.sessions.values()].flatMap((earlier) => earlier.recalled);
    const changed = recalled.filter(({ inserted, text }) => text !== inserted);
    return [this.draft, ...changed.map(({ text }) => text)].filter((text) => unended(text) !== "");
  }

  /** Forgets everything, for good: the browser is signed out, or its user leaves the page. */
  forgets(): void {
    this.draft = "";
    this.sessions.clear();
    this.shows(null);
  }
}

/** What the composer says under its field while Insert is disabled, and nothing while it is not. */
export function waiting({ lost, drives }: { lost: boolean; drives: boolean }): string {
  if (lost) {
    return "Not connected. The text is kept; Insert works again once connected.";
  }
  return drives
    ? ""
    : "This page cannot type into the session now. The text is kept; Insert works again once it can.";
}
