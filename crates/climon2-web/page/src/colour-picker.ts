// Draws a colour picker, and hears what the user chooses in it (resolution
// #1139, items 35 and 42; WANN-07 of the web monitor acceptance documents).
// It is one stop of the keyboard, which stays on the picker as a whole: the
// arrow keys go from choice to choice, and each is chosen as it is reached.
// What is saved when is colouring.ts's, and which choices there are
// swatches.ts's.
//
// It is made in the element that it is given, so that any editor can have one.
import { circle } from "./colours";
import { hearsPlain } from "./plain-keys";
import { ARROWS, type Colour, ROWS, named } from "./swatches";

export class ColourPicker {
  private readonly swatches = new Map<Colour, HTMLElement>();
  private colour: Colour | undefined;

  /** A picker in `host`, a list box, which has `name` say the chosen colour in words. `chooses` hears each choice. */
  constructor(
    private readonly host: HTMLElement,
    private readonly name: HTMLElement,
    private readonly chooses: (colour: Colour) => void,
    signal: AbortSignal,
  ) {
    host.replaceChildren(...ROWS.flat().map((colour) => this.swatch(colour, signal)));
    const arrows = Object.entries(ARROWS).map(([key, goes]) => [key, () => chooses(goes(this.colour ?? null))]);
    hearsPlain(host, Object.fromEntries(arrows), signal);
  }

  /** Whether it has the keyboard. */
  get focused(): boolean {
    return document.activeElement === this.host;
  }

  /** Gives it the keyboard. */
  focus(): void {
    this.host.focus();
  }

  /** Draws it on `colour`. A screen reader is told when that changes, and not when it is told again. */
  draw(colour: Colour): void {
    if (colour === this.colour) {
      return;
    }
    this.colour = colour;
    this.name.textContent = named(colour);
    for (const [one, swatch] of this.swatches) {
      swatch.setAttribute("aria-selected", String(one === colour));
      if (one === colour) {
        this.host.setAttribute("aria-activedescendant", swatch.id);
      }
    }
  }

  private swatch(colour: Colour, signal: AbortSignal): HTMLElement {
    const swatch = document.createElement("span");
    swatch.id = `${this.host.id}-${colour ?? "none"}`;
    swatch.setAttribute("role", "option");
    swatch.setAttribute("aria-label", named(colour));
    swatch.title = named(colour);
    if (colour === null) {
      swatch.textContent = "∅";
    } else {
      swatch.style.backgroundColor = circle(colour).fill;
    }
    const chosen = () => {
      // A screen reader clicks without a press, which would bring the keyboard here.
      this.focus();
      this.chooses(colour);
    };
    swatch.addEventListener("click", chosen, { signal });
    this.swatches.set(colour, swatch);
    return swatch;
  }
}
