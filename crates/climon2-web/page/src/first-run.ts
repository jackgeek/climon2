// The first-run hint of the web view (WPREF-04; resolutions #1137, #1141,
// item 13, and #1142, item 30): how to open the commands and how to leave the
// session, by the keys actually bound or by touch. The first web view of a
// climon2 home that draws it in full has shown it for all of them: that is
// the web view preference `first_run_hint_shown`.
//
// It is a toast in every way but one: the page makes it, for what it says is
// the page's to know. The web monitor's own toasts go first. One that comes
// takes its place, and it has its whole time again after that one.
import { type Bound, first } from "./commands";
import type { Setup, Toast } from "./messages";
import type { Mode } from "./routing";

/** Its number. The web monitor numbers its toasts from 1. */
export const HINT = 0;

/** How long it shows, in ms: as long as the terminal monitor's tips, for it says two things. */
export const SHOWN = 8000;

/** When the load screen has gone, in ms from when the page was opened: the second it is held and its fade (main.css). It lies over all before that. */
export const LOADED = 1600;

/** What the hint is made of. */
export type Known = {
  setup: Pick<Setup, "show_key_hints">;
  now: { first_run_hint_shown: boolean; key_mode: Mode };
  layout: { wide: boolean; touch: boolean };
  bindings: Bound | undefined;
};

/** The hint for a device that is used by a finger. A phone's sheet has the sessions and the commands. */
function tapped({ wide }: Known["layout"]): string {
  const menu = "☰ (Sessions and commands)";
  return wide
    ? `Tap Commands, the first button of the toolbar, or ${menu} to leave the session`
    : `Tap ${menu} for commands and to leave the session`;
}

/** The hint for a keyboard, by the first key of each command that has one. */
function pressed(bindings: Bound, mode: Mode): string | undefined {
  const ways = [
    ["palette", "for commands"],
    ["focus.next", "to leave the session"],
  ].flatMap(([id, does]) => {
    const key = first(id, bindings, mode);
    return key === undefined ? [] : [`${key} ${does}`];
  });
  return ways.length > 0 ? `Press ${ways.join(", and ")}` : undefined;
}

/** What the hint says now. Nothing when it is not to be shown: it was, the user has key hints off, or the keys are not known yet. */
export function words({ setup, now, layout, bindings }: Known): string | undefined {
  if (!setup.show_key_hints || now.first_run_hint_shown || !bindings) {
    return undefined;
  }
  return layout.touch ? tapped(layout) : pressed(bindings, now.key_mode);
}

/** What the hint asks of the page. */
export type Asks = {
  /** What it says now, if it is to be shown. */
  words(): string | undefined;
  /** Has the page show `toast` where it is clear, or none. */
  shows(toast: Toast | null): void;
  /** It was drawn in full: it is not shown again in any browser. */
  shown(): void;
};

export class FirstRun {
  /** What it says while it is the toast to be shown. */
  private offered: string | undefined;
  /** What it said when it was drawn in full. It says that until it is over. */
  private drawn: string | undefined;
  /** Whether nothing keeps it from being shown but another toast. */
  private ready = false;
  /** Whether the web monitor has a toast to be shown. */
  private waits: boolean | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly asks: Asks) {}

  /** A connection is there, whose web monitor has told no toast yet. The load screen lies over the page for `covered` ms more. */
  begins(covered: number): void {
    this.stops();
    this.waits = false;
    // What one connection showed is not shown again by the next.
    if (this.drawn === undefined) {
      this.timer = setTimeout(() => {
        this.ready = true;
        this.looks();
      }, covered);
    }
  }

  /** The web monitor has the page show `toast`, or none. */
  tells(toast: Toast | null): void {
    // First: what the page then shows has it look again at once.
    this.waits = toast !== null;
    if (this.ready) {
      clearTimeout(this.timer);
    }
    this.offered = undefined;
    this.asks.shows(toast);
    this.looks();
  }

  /** What it says, or whether it is to be shown, may have changed. */
  looks(): void {
    if (!this.ready || this.waits) {
      return;
    }
    const text = this.drawn ?? this.asks.words();
    if (text !== this.offered) {
      this.offered = text;
      this.asks.shows(hint(text));
    }
  }

  /** It is on the page in full. */
  appears(): void {
    this.drawn = this.offered;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.stops();
      this.asks.shows(null);
    }, SHOWN);
    this.asks.shown();
  }

  /** It is over: its user dismissed it, or the page shows nothing more. */
  stops(): void {
    clearTimeout(this.timer);
    this.ready = false;
    this.offered = undefined;
  }
}

/** The toast that says `text`, or none without. */
function hint(text: string | undefined): Toast | null {
  if (text === undefined) {
    return null;
  }
  return { id: HINT, kind: "hint", session: null, machine: null, state: null, text, detail: null, remaining_ms: SHOWN };
}
