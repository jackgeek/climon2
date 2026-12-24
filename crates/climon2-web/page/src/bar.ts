// The lost-connection bar (resolution #1015, items 2 to 5 and 8; #1139,
// items 1 to 5): it lies over the whole web view from the moment the
// connection is lost, says what is lost and when the page was last told
// something, and flashes when what the user does is thrown away. While it
// shows, the view is marked stale, which the stylesheet draws.
//
// Its words are written once, when it is shown, so that a screen reader
// says them once. A flash changes how it looks and nothing that it says.
// What it holds is decided in loss.ts.
import { type Lost, clock } from "./loss";

/** How long a flash lasts, in ms. */
export const FLASH = 600;

/** A part of the document that is shown or not, and looks as its classes say. */
type Part = { classList: Pick<DOMTokenList, "add" | "remove"> };

/** A part of the document that holds words. */
type Words = Pick<HTMLElement, "textContent">;

export class Bar {
  private timer: ReturnType<typeof setTimeout> | undefined;

  /** The bar is `bar`, with its words in `says` and its time in `at`, over `view`. */
  constructor(
    private readonly bar: Part & Pick<HTMLElement, "hidden">,
    private readonly says: Words,
    private readonly at: Words,
    private readonly view: Part,
  ) {}

  /** Shows `lost` over the view, which is stale from now on. */
  show(lost: Lost): void {
    this.says.textContent = lost.says;
    this.at.textContent = `last update ${clock(new Date(lost.heard))}`;
    this.bar.hidden = false;
    this.view.classList.add("stale");
  }

  /** Something that the user did was thrown away: the bar flashes. */
  flash(): void {
    clearTimeout(this.timer);
    this.bar.classList.add("flash");
    this.timer = setTimeout(() => this.bar.classList.remove("flash"), FLASH);
  }

  /** Shows nothing any more, and the view is not stale. */
  clear(): void {
    clearTimeout(this.timer);
    this.bar.hidden = true;
    this.bar.classList.remove("flash");
    this.view.classList.remove("stale");
    this.says.textContent = "";
    this.at.textContent = "";
  }
}
