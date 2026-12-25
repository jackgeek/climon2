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
  /** Tells the user none of `texts` any more. */
  unsays(texts: string[]): void;
};

/** How the user leaves full screen: by the button, which works anywhere, and by Escape where the page has it and where it has not. */
const BUTTON = "Press the Full screen button again to leave full screen";
const HOLD = "Hold Escape to leave full screen";
const PRESS = "Press Escape to leave full screen";

/** How the user leaves full screen, with Escape `locked` or not. */
function wayOut(locked: boolean, touch: boolean): string {
  if (touch) {
    return BUTTON;
  }
  return locked ? HOLD : PRESS;
}

/** Asks `keyboard` for Escape, and returns whether the page has it. */
async function locks(keyboard: KeyboardLock | undefined): Promise<boolean> {
  let locked = false;
  const given = () => {
    locked = true;
  };
  await keyboard?.lock(["Escape"]).then(given, () => {});
  return locked;
}

/** Whether a page fills the screen. */
const full = (document: Document) => Boolean(document.fullscreenElement);

/** Shows on each of the buttons what the browser says. A browser with no full screen for a page has none of them. */
function draw({ document, buttons }: Around): void {
  for (const button of buttons) {
    button.hidden = !document.fullscreenEnabled;
    button.setAttribute("aria-pressed", `${full(document)}`);
  }
}

/** Enters full screen, or leaves it. */
function press(document: Document): void {
  const done = full(document) ? document.exitFullscreen() : document.documentElement.requestFullscreen();
  // A browser that refuses changes nothing, and nothing is said of it.
  done.catch(() => {});
}

/** The page fills the screen now: Escape is the session's if it can be, and the user is told how to leave. */
async function entered({ document, keyboard, touch, says }: Around, signal: AbortSignal): Promise<void> {
  const locked = await locks(keyboard);
  // It may be over by now, and so may the view.
  if (full(document) && !signal.aborted) {
    says(wayOut(locked, touch()));
  }
}

/** Has each of the buttons do so until `signal`. */
export function fullScreen(around: Around, signal: AbortSignal): void {
  const { document, keyboard, buttons, unsays } = around;
  const unlocks = () => keyboard?.unlock();
  const left = () => {
    unlocks();
    unsays([BUTTON, HOLD, PRESS]);
  };
  const changes = () => {
    draw(around);
    void (full(document) ? entered(around, signal) : left());
  };
  for (const button of buttons) {
    button.addEventListener("click", () => press(document), { signal });
  }
  document.addEventListener("fullscreenchange", changes, { signal });
  signal.addEventListener("abort", unlocks);
  draw(around);
  if (full(document)) {
    // The user was told as they entered it.
    void locks(keyboard);
  }
}
