// Draws the key row of a touch device, and hears it: the keys and buttons of
// the preference `key_row`, in its order. A key makes a press of its own
// (chords.ts) with the modifiers that are down (modifiers.ts). The document
// hears that press as it hears a keyboard's, so the prefix, the key modes and
// the commands hold for it too. A key that is held may repeat (hold.ts). The
// buttons are in the document already, and view.ts hears them.
import { type Chord, prefixed, pressed, written } from "./chords";
import { Hold, repeats } from "./hold";
import { MODIFIERS, type Modifier, Modifiers } from "./modifiers";
import type { Key } from "./typing";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The buttons, by their names in the preference. */
const BUTTONS: Record<string, string> = {
  "web.compose": "key-compose",
  "web.copy": "key-copy",
  "web.font_smaller": "key-smaller-font",
  "web.font_larger": "key-larger-font",
  "web.full_screen": "key-full-screen",
  "web.settings": "key-settings",
};

/** The button of the header that does what one of the row does. */
const TWINS: Record<string, string> = {
  "web.compose": "compose",
  "web.copy": "copy",
  "web.font_smaller": "smaller-font",
  "web.font_larger": "larger-font",
  "web.full_screen": "full-screen",
  "web.settings": "settings",
};

/** The buttons of the header that are tabs of the sheet that its first button opens, which it has where the row shows. */
const TABS = ["commands", "keys"];

/**
 * What a key shows, what it is called where that is not its name, and what
 * assistive technology calls it where it shows a short form of that: who
 * speaks to the computer says what they see.
 */
const KEYS: Record<string, [string, string, string?] | undefined> = {
  Left: ["←", "Left"],
  Down: ["↓", "Down"],
  Up: ["↑", "Up"],
  Right: ["→", "Right"],
  PageUp: ["PgUp", "Page up", "Page up, PgUp"],
  PageDown: ["PgDn", "Page down", "Page down, PgDn"],
  Delete: ["Del", "Delete", "Delete, Del"],
  prefix: ["Prefix", "Prefix"],
};

/** What the key or button that the preference calls `name` shows, in the row in its editor and to assistive technology, and what it is called. */
export function face(name: string): { shows: string | Node; called: string; label: string } {
  const button = BUTTONS[name];
  if (button) {
    const icon = element(button).querySelector("svg") as Element;
    const called = element(button).title;
    return { shows: icon.cloneNode(true), called, label: called };
  }
  const [shows, called, label = called] = KEYS[name] ?? [name, name];
  return { shows, called, label };
}

/** What the row asks of the view. */
export type Around = {
  /** Presses a key where the keyboard is: `press` is to be heard by the document. */
  presses(press: KeyboardEvent): void;
  /** Types `text` into the session, as an on-screen keyboard does. */
  types(text: string): void;
  /** Has a screen reader say `text`, which nobody sees. */
  announces(text: string): void;
};

export class KeyRow {
  private readonly modifiers = new Modifiers((text) => {
    // A web view that is closed says nothing more.
    if (!this.signal.aborted) {
      this.around.announces(text);
    }
  });
  private readonly keys = new Map<string, HTMLButtonElement>();
  /** The names that are drawn. */
  private drawn = "";
  /** What the monitor library calls the prefix. */
  private prefix = "";
  /** The press that the row is making. */
  private making: KeyboardEvent | undefined;
  /** The key that a finger holds. What was armed is for all of the hold. */
  private readonly hold = new Hold(() => {
    this.modifiers.drops();
    this.marks();
  });
  /** Whether the connection is lost. Nothing repeats then. */
  private lost = false;

  constructor(
    private readonly around: Around,
    private readonly signal: AbortSignal,
  ) {
    // A long press opens no menu over the row.
    element("key-row").addEventListener("contextmenu", (event) => event.preventDefault(), { signal });
    signal.addEventListener("abort", () => this.hold.ends());
  }

  /** Whether a modifier waits for the next key. */
  get holds(): boolean {
    return this.modifiers.down.length > 0;
  }

  /** Whether `press` is of the row's making. */
  made(press: KeyboardEvent): boolean {
    return press === this.making;
  }

  /** Shows the keys and buttons `names` if it is `shown`. A modifier that nobody sees is down no more. A held key repeats no more without the row, or once the connection is `lost`. */
  draw(shown: boolean, names: readonly string[], prefix: string, lost: boolean): void {
    element("key-row").hidden = !shown;
    for (const [name, twin] of Object.entries(TWINS)) {
      element(twin).classList.toggle("elsewhere", shown && names.includes(name));
    }
    for (const tab of TABS) {
      element(tab).classList.toggle("elsewhere", shown);
    }
    this.prefix = prefix;
    this.lost = lost;
    if (!shown || lost) {
      this.hold.ends();
    }
    if (!shown) {
      this.modifiers.clears();
    }
    if (this.drawn !== names.join()) {
      this.drawn = names.join();
      this.places(names);
    }
    this.marks();
  }

  /** What the keys are for has changed: a held key repeats no more, and what was armed is released, as a prefix is dropped. */
  drops(): void {
    this.hold.ends();
    this.modifiers.drops();
    this.marks();
  }

  /** A keyboard's `press`, for the session. Whether it was joined with the modifiers, and is used up by that. */
  joins(press: Key & Pick<KeyboardEvent, "repeat">): boolean {
    const goes = this.modifiers.joins(press);
    if (goes !== undefined) {
      this.goes(goes, press.repeat);
    }
    return goes !== undefined;
  }

  /** `text` came for the session with no key press. Whether it was joined with the modifiers, and is used up by that. */
  takes(text: string): boolean {
    const { holds } = this;
    if (holds) {
      this.goes(written(text, this.modifiers.takes()));
    }
    return holds;
  }

  private goes(goes: Chord | string, repeat = false): void {
    if (typeof goes === "string") {
      this.around.types(goes);
    } else {
      this.making = new KeyboardEvent("keydown", { ...goes, repeat, bubbles: true, cancelable: true });
      this.around.presses(this.making);
      this.making = undefined;
    }
    this.marks();
  }

  /** Puts the keys and buttons in their order. What had the keyboard keeps it. */
  private places(names: readonly string[]): void {
    // The finger may be on another key now.
    this.hold.ends();
    const row = element("key-row");
    const focused = document.activeElement as HTMLElement;
    const buttons = new Map(Object.entries(BUTTONS).map(([name, id]) => [name, element(id)]));
    const missing = [...buttons].filter(([name]) => !names.includes(name)).map(([, button]) => button);
    for (const [name, button] of buttons) {
      // Whether it is hidden is for others to say: Full screen is where the browser has none.
      button.classList.toggle("left-out", !names.includes(name));
    }
    const shown = names.map((name) => buttons.get(name) ?? this.key(name));
    const { scrollLeft } = row;
    row.replaceChildren(...missing, ...shown);
    row.scrollLeft = scrollLeft;
    if (row.contains(focused)) {
      focused.focus();
    }
  }

  /** The key `name`, made once. */
  private key(name: string): HTMLButtonElement {
    const made = this.keys.get(name);
    if (made) {
      return made;
    }
    const key = document.createElement("button");
    const { shows, label } = face(name);
    key.type = "button";
    key.className = "key";
    key.dataset.key = name;
    key.append(shows);
    key.setAttribute("aria-label", label);
    const { signal } = this;
    const taps = ({ detail }: MouseEvent) => {
      if (!this.hold.made(name, detail)) {
        this.taps(name);
      }
    };
    key.addEventListener("click", taps, { signal });
    if (repeats(name)) {
      key.addEventListener("pointerdown", (event) => this.touches(name, key, event), { signal });
      for (const end of ["pointerup", "pointercancel", "pointerleave"]) {
        key.addEventListener(end, () => this.hold.ends(), { signal });
      }
    }
    this.keys.set(name, key);
    return key;
  }

  /** A finger, or the main button of a mouse, came down on `key`, called `name`. */
  private touches(name: string, key: HTMLElement, { pointerId, isPrimary, button }: PointerEvent): void {
    if (!isPrimary || button !== 0) {
      return;
    }
    // Else the browser would not say that the finger leaves the key.
    key.releasePointerCapture(pointerId);
    let chord: Chord | undefined;
    this.hold.begins(name, (repeat) => {
      chord ??= pressed(name, this.modifiers.down);
      this.goes(chord, repeat);
    });
    if (this.lost) {
      this.hold.ends();
    }
  }

  /** The user tapped the key `name`. The prefix is pressed as it is, and what is armed waits for the key after it. */
  private taps(name: string): void {
    if (MODIFIERS.includes(name as Modifier)) {
      this.modifiers.tap(name as Modifier);
      this.marks();
    } else {
      this.goes(name === "prefix" ? prefixed(this.prefix) : pressed(name, this.modifiers.takes()));
    }
  }

  /** Has each modifier look and be called as it is held. */
  private marks(): void {
    for (const modifier of MODIFIERS) {
      const key = this.keys.get(modifier);
      const state = this.modifiers.state(modifier);
      key?.classList.toggle("armed", state === "armed");
      key?.classList.toggle("locked", state === "locked");
      key?.setAttribute("aria-label", state ? `${modifier}, ${state}` : modifier);
    }
  }
}
