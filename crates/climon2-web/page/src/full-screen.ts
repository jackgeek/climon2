// The buttons that show the page in full screen and leave it again (#1934).
// The whole document fills the screen, so everything that the page ever
// shows is in it: a panel, the lost-connection bar and the pairing page too.
//
// Only a press of a button enters it. The browser has ways of its own out of
// it, such as Escape, which the page does not hear of as a key: so the
// buttons say what the browser says, and never what was asked of it.
//
// Where the browser has a keyboard lock, the page asks for Escape while it
// fills the screen (#2211): Escape is the session's then, and holding it is
// the browser's way out, which no page can take. A browser without one, or
// that refuses it, leaves by Escape. The page says which of them holds.

/** The browser's keyboard lock (the Keyboard Lock API), which TypeScript's own types do not have. */
export type KeyboardLock = { lock(keys: string[]): Promise<void>; unlock(): void };

/** What full screen has to do with. */
export type Around = {
  document: Document;
  /** The browser's keyboard lock, in a browser that has one. */
  keyboard: KeyboardLock | undefined;
  buttons: HTMLElement[];
  /** Whether the device is touch-primary, and so may have no Escape. */
  touch(): boolean;
  /** Tells the user `text`. */
  says(text: string): void;
};

/** How the user leaves full screen, with Escape `locked` or not. The button leaves it anywhere. */
function wayOut(locked: boolean, touch: boolean): string {
  if (touch) {
    return "Press the Full screen button again to leave full screen";
  }
  return `${locked ? "Hold" : "Press"} Escape to leave full screen`;
}

/** Asks `keyboard` for Escape, and returns whether the page has it. */
async function locks(keyboard: KeyboardLock | undefined): Promise<boolean> {
  try {
    await keyboard?.lock(["Escape"]);
    return keyboard !== undefined;
  } catch {
    return false;
  }
}

/** Has each of the buttons do so until `signal`. A browser with no full screen for a page has none of them. */
export function fullScreen(around: Around, signal: AbortSignal): void {
  const { document, keyboard, buttons, touch, says } = around;
  const full = () => Boolean(document.fullscreenElement);
  const draw = () => {
    for (const button of buttons) {
      button.hidden = !document.fullscreenEnabled;
      button.setAttribute("aria-pressed", `${full()}`);
    }
  };
  const press = () => {
    const done = full() ? document.exitFullscreen() : document.documentElement.requestFullscreen();
    // A browser that refuses changes nothing, and nothing is said of it.
    done.catch(() => {});
  };
  const enters = async () => {
    const locked = await locks(keyboard);
    // It may be over by now, and so may the view.
    if (full() && !signal.aborted) {
      says(wayOut(locked, touch()));
    }
  };
  const changes = () => {
    draw();
    if (full()) {
      void enters();
    } else {
      keyboard?.unlock();
    }
  };
  for (const button of buttons) {
    button.addEventListener("click", press, { signal });
  }
  document.addEventListener("fullscreenchange", changes, { signal });
  signal.addEventListener("abort", () => keyboard?.unlock());
  draw();
  if (full()) {
    // The user was told as they entered it.
    void locks(keyboard);
  }
}
