// Draws the key row of a touch device, and hears it: the keys and buttons of
// the preference `key_row`, in its order. A key makes a press of its own
// (chords.ts) with the modifiers that are down (modifiers.ts). The document
// hears that press as it hears a keyboard's, so the prefix, the key modes and
// the commands hold for it too. The buttons are in the document already, and
// view.ts hears them.
import { type Chord, prefixed, pressed, written } from "./chords";
import { MODIFIERS, type Modifier, Modifiers } from "./modifiers";
import type { Key } from "./typing";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The buttons, by their names in the preference. */
const BUTTONS: Record<string, string> = {
  "sessions.large": "key-sessions",
  "web.compose": "key-compose",
  "web.copy": "key-copy",
  "web.font_smaller": "key-smaller-font",
  "web.font_larger": "key-larger-font",
  "web.settings": "key-settings",
};
/** Full screen has no name in the preference. It is always there, before Settings. */
const FULL_SCREEN = "key-full-screen";

/** What a key shows, and what it is called where that is not its name. */
const KEYS: Record<string, [string, string] | undefined> = {
  Left: ["←", "Left"],
  Down: ["↓", "Down"],
  Up: ["↑", "Up"],
  Right: ["→", "Right"],
  PageUp: ["PgUp", "Page up"],
  PageDown: ["PgDn", "Page down"],
  Delete: ["Del", "Delete"],
  prefix: ["Prefix", "Prefix"],
};

/** What the key or button that the preference calls `name` shows, in the row and in its editor, and what it is called. */
export function face(name: string): { shows: string | Node; called: string } {
  const button = BUTTONS[name];
  if (button) {
    const icon = element(button).querySelector("svg") as Element;
    return { shows: icon.cloneNode(true), called: element(button).title };
  }
  const [shows, called] = KEYS[name] ?? [name, name];
  return { shows, called };
}

/** What the row asks of the view. */
export type Around = {
  /** Presses a key where the keyboard is: `press` is to be heard by the document. */
  presses(press: KeyboardEvent): void;
  /** Types `text` into the session, as an on-screen keyboard does. */
  types(text: string): void;
};

export class KeyRow {
  private readonly modifiers = new Modifiers();
  private readonly keys = new Map<string, HTMLButtonElement>();
  /** The names that are drawn. */
  private drawn = "";
  /** What the monitor library calls the prefix. */
  private prefix = "";
  /** The press that the row is making. */
  private making: KeyboardEvent | undefined;

  constructor(
    private readonly around: Around,
    private readonly signal: AbortSignal,
  ) {}

  /** Whether a modifier waits for the next key. */
  get holds(): boolean {
    return this.modifiers.down.length > 0;
  }

  /** Whether `press` is of the row's making. */
  made(press: KeyboardEvent): boolean {
    return press === this.making;
  }

  /** Shows the keys and buttons `names` if it is `shown`. A modifier that nobody sees is down no more. */
  draw(shown: boolean, names: readonly string[], prefix: string): void {
    element("key-row").hidden = !shown;
    this.prefix = prefix;
    if (!shown) {
      this.modifiers.clears();
    }
    if (this.drawn !== names.join()) {
      this.drawn = names.join();
      this.places(names);
    }
    this.marks();
  }

  /** What the keys are for has changed: what was armed is released, as a prefix is dropped. */
  drops(): void {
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
    const row = element("key-row");
    const focused = document.activeElement as HTMLElement;
    const buttons = new Map(Object.entries(BUTTONS).map(([name, id]) => [name, element(id)]));
    const missing = [...buttons].filter(([name]) => !names.includes(name)).map(([, button]) => button);
    for (const [name, button] of buttons) {
      button.hidden = !names.includes(name);
    }
    const shown = names.flatMap((name) => {
      const button = buttons.get(name) ?? this.key(name);
      return name === "web.settings" ? [element(FULL_SCREEN), button] : [button];
    });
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
    const { shows, called } = face(name);
    key.type = "button";
    key.className = "key";
    key.dataset.key = name;
    key.append(shows);
    key.setAttribute("aria-label", called);
    key.addEventListener("click", () => this.taps(name), { signal: this.signal });
    this.keys.set(name, key);
    return key;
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
