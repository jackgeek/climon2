// The lost-connection bar (resolution #1015, items 2 to 5 and 8; #1139,
// items 1 to 5): it lies over the whole web view from the moment the
// connection is lost, says what is lost and when the page was last told
// something, and flashes when what the user does is thrown away. While it
// shows, the view is marked stale, which the stylesheet draws.
//
// Its words are written when they change and not again, so that a screen
// reader says them once. A flash changes how it looks and nothing that it
// says, and so does an attempt to connect, which the document has a screen
// reader leave out. What the bar says is decided in loss.ts, and how it
// stands with the attempts in attempts.ts.
import type { Trying } from "./attempts";
import { type Lost, type Offer, clock } from "./loss";

/** How long a flash lasts, in ms. */
export const FLASH = 600;

/** What the bar's button says for each thing that it does. */
const OFFERS: Record<Offer, string> = { retry: "Retry now", reconnect: "Reconnect", reload: "Reload" };

/** A part of the document that is shown or not. */
type Shown = Pick<HTMLElement, "hidden">;

/** A part of the document that looks as its classes say. */
type Part = Shown & { classList: Pick<DOMTokenList, "add" | "contains" | "remove"> };

/** A part of the document that holds words. */
type Words = Pick<HTMLElement, "textContent">;

/** The parts of the document that the bar draws in. */
export type Parts = {
  bar: Part;
  /** What is lost. */
  says: Words;
  /** When the page was last told something. */
  at: Words;
  /** Says that an attempt is under way. */
  trying: Shown;
  /** The button with which the user does what the page offers. */
  retry: Words & Pick<HTMLElement, "setAttribute">;
  /** What is said of an outage that goes on. */
  more: Shown;
  /** The web view, which the bar lies over. */
  view: Part;
};

/** Has `words` say `text`. */
function write(words: Words, text: string): void {
  if (words.textContent !== text) {
    words.textContent = text;
  }
}

export class Bar {
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly parts: Parts) {}

  /** Shows `lost` over the view, which is stale from now on. A page that has shown nothing yet shows the bar alone. */
  show({ says, heard }: Lost): void {
    const { parts } = this;
    write(parts.says, says);
    write(parts.at, heard === undefined ? "" : `last update ${clock(new Date(heard))}`);
    parts.bar.hidden = false;
    parts.view.hidden = false;
    parts.view.classList.add("stale");
  }

  /** Says how it stands with the attempts to connect. */
  tries({ now, stuck, offers }: Trying): void {
    const { trying, retry, more } = this.parts;
    write(retry, OFFERS[offers]);
    trying.hidden = !now;
    // One that was disabled would lose the keyboard as it is pressed.
    retry.setAttribute("aria-disabled", `${now}`);
    more.hidden = !stuck;
  }

  /** Something that the user did was thrown away: the bar flashes. Whether it does so anew, and not still. */
  flash(): boolean {
    const { classList } = this.parts.bar;
    const anew = !classList.contains("flash");
    clearTimeout(this.timer);
    classList.add("flash");
    this.timer = setTimeout(() => classList.remove("flash"), FLASH);
    return anew;
  }

  /** Shows nothing any more, and the view is not stale. */
  clear(): void {
    const { bar, says, at, view } = this.parts;
    clearTimeout(this.timer);
    bar.hidden = true;
    bar.classList.remove("flash");
    view.classList.remove("stale");
    write(says, "");
    write(at, "");
    this.tries({ now: false, stuck: false, offers: "retry" });
  }
}
