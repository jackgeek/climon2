// The bell of the web view (#1401; resolution #1137, "Toasts and the bell";
// WTOAST-04 of the web monitor acceptance documents): one short sound for a
// toast that says that a session needs attention or has ended. Which toasts
// ring, and that each does so once, is the web monitor's to say (web view
// protocol, `bell`). The page makes the sound only where the user is, and
// only if they turned the bell on.
//
// A browser lets a page make no sound until its user has clicked, tapped or
// pressed a key in it. So the page has its sound ready from the first such
// act on. A bell that comes before that is not heard. The page says so once,
// and the sound is not made up later.

/** What makes the sound (sound.ts). */
export type Sound = {
  /** Whether the browser lets it be heard now. */
  readonly ready: boolean;
  /** Asks the browser to let it be heard, which it may do later or never. */
  wakes(): void;
  /** Is heard once. */
  plays(): void;
  /** Gives back what the browser gave for it. */
  close(): void;
};

/** What the bell asks of the rest of the page. */
export type Around = {
  /** Makes the sound. It throws in a browser that has none. */
  sound(): Sound;
  /** Whether the page can be seen and has the keyboard. */
  focused(): boolean;
  /** Tells the user `text`. */
  says(text: string): void;
};

/** What the page says of a bell that the browser did not let it sound. */
export const REFUSED = "The browser blocked the bell. Click, tap or press a key here, and the next one sounds.";
/** What it says in a browser that makes no sound for a page. */
export const NONE = "This browser cannot sound the bell";

export class Bell {
  private on = false;
  private sound: Sound | undefined;
  /** Whether the user was told that it is not heard, since it last was. */
  private told = false;

  constructor(private readonly around: Around) {}

  /** The user has the bell `on`, or not. */
  turns(on: boolean): void {
    if (on === this.on) {
      return;
    }
    this.on = on;
    if (on) {
      this.sound = this.made();
      this.wakes();
    } else {
      this.close();
    }
  }

  /** The user did something in the page, by which the browser may let it be heard. */
  wakes(): void {
    if (this.sound?.ready === false) {
      this.sound.wakes();
    }
  }

  /** The bell rings for a toast. */
  rings(): void {
    if (!this.on || !this.around.focused()) {
      return;
    }
    if (this.sound?.ready) {
      this.sound.plays();
      this.told = false;
    } else {
      this.explains();
    }
  }

  /** It is off, and holds nothing of the browser's. */
  close(): void {
    this.on = this.told = false;
    this.sound?.close();
    this.sound = undefined;
  }

  /** Tells the user, once, why the bell is not heard. */
  private explains(): void {
    if (!this.told) {
      this.told = true;
      this.around.says(this.sound ? REFUSED : NONE);
    }
  }

  private made(): Sound | undefined {
    try {
      return this.around.sound();
    } catch {
      return undefined;
    }
  }
}

/**
 * What a browser takes for an act of its user's, by which it may let a page
 * be heard. Each counts in one browser at least: a mouse as it is pressed, a
 * finger as it is lifted.
 */
const WAYS = ["mousedown", "pointerup", "touchend", "click", "keydown"];

/** Tells `bell`, asked for anew each time, of all that the user does in `page`, until `signal`. */
export function hears(page: EventTarget, bell: () => Pick<Bell, "wakes">, signal: AbortSignal): void {
  for (const way of WAYS) {
    page.addEventListener(way, () => bell().wakes(), { capture: true, signal });
  }
}
