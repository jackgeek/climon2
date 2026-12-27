// Brings each key press of the web view, and each text that comes without
// one, to the routing (routing.ts), and says what becomes of it: whether the
// browser and the part of the page with the keyboard get the key, which
// command runs, and what the session is sent for it.
//
// A key that is a command's own, or a prefix, is used up here. Neither the
// session nor the browser hears of it, also when the command cannot run now.
// Only a text field of the page keeps the keys that edit text there (`edits`).
// Every other key goes on: to xterm.js, which sends it to the session, or to
// the part of the page that has the keyboard.
//
// To run a command from elsewhere than the keyboard, nothing here is needed.
// A key of the key row (key-row.ts) comes to `press` with an event of the
// page's making, so that a prefix and the key modes hold for it too.
import { bytes, character, counts, edits, named, sent } from "./keys";
import type { Bindings } from "./messages";
import { Keymap, type Mode, type Resolved, Routing, type Scope } from "./routing";
import { type Key, pastes } from "./typing";

/** Where the keyboard is: in the session's terminal, in the sidebar, in a text field of the page, or anywhere else on it. */
export type Place = "session" | "sidebar" | "text" | "elsewhere";

/** What becomes of a key. */
export type Does = {
  /** Whether it is used up: nothing else of the page and the browser gets it. */
  used: boolean;
  /** The ID of the command that it runs. */
  run?: string;
  /** What the session is sent for it, before the key itself where that goes on. */
  types?: string;
};

const ON: Does = { used: false };
const USED: Does = { used: true };

/** What a key does that runs nothing. */
type Unrun = Exclude<Resolved, object>;

/** No key is anybody's before the web monitor has told the table. */
const NOTHING = { prefix: "", commands: [] };

export class Router {
  private keymap = new Keymap(NOTHING);
  private readonly routing: Routing;
  /** What the keys were for at the last look: a session, what covers it and who controls it. */
  private target: string | undefined;
  /** Whether the key that is held down was used up. */
  private used = false;
  /** Whether the page made the key itself, and no keyboard: then no browser pastes by it, and its Alt is Alt on a Mac too. */
  private made: boolean | undefined;

  constructor(
    mode: Mode,
    private readonly apple: boolean,
  ) {
    this.routing = new Routing(this.keymap, mode);
  }

  /** Whether Option gives other characters, and Ctrl+V does not paste. */
  private get mac(): boolean {
    return this.apple && !this.made;
  }

  /** The keys go by `bindings` and `mode` from now on, and are for `target`. A prefix that waited for another one is dropped. Whether it is another one. */
  at(bindings: Bindings | undefined, mode: Mode, target: string): boolean {
    this.keymap = new Keymap(bindings ?? NOTHING);
    this.routing.rebind(this.keymap);
    this.routing.switch(mode);
    const other = target !== this.target;
    if (other) {
      this.target = target;
      this.routing.retarget();
    }
    return other;
  }

  /** Whether a prefix waits for the key after it. */
  get waits(): boolean {
    return this.routing.pending;
  }

  /** What the prefix sends. */
  get prefix(): string {
    return bytes(this.keymap.prefix);
  }

  /** The next key goes to the session, whatever it is bound to. */
  sendNext(): void {
    this.routing.sendNext();
  }

  /**
   * The user pasted, with the keyboard at `place`. What the session is sent
   * before the text: a prefix that waited, once.
   */
  pasted(place: Place): string {
    return this.routing.paste() && place === "session" ? this.prefix : "";
  }

  /**
   * `press` was made with the keyboard at `place`, while the element whose
   * own keys are those of the scope `inside` has the keys, if one has. A key that is held down does nothing more,
   * unless it is typed. The page `made` the press itself, for the key row,
   * or a keyboard did.
   */
  press(press: Key & Pick<KeyboardEvent, "repeat">, place: Place, inside: Scope | undefined, made = false): Does {
    this.made = made;
    if (!counts(press)) {
      return ON;
    }
    if (press.repeat) {
      return this.used ? USED : ON;
    }
    const does = this.does(press, place, inside);
    this.used = does.used;
    return does;
  }

  private does(press: Key, place: Place, inside: Scope | undefined): Does {
    const key = named(press, this.mac);
    const run = this.asked(key, inside);
    if (run !== undefined) {
      return { used: true, run };
    }
    if (this.left(press, key, place)) {
      return ON;
    }
    const { sentOn } = this;
    const resolved = this.routing.press(key);
    if (typeof resolved === "object") {
      return { used: true, ...resolved };
    }
    return resolved === "wait" ? USED : this.goes(resolved, press, place, sentOn);
  }

  /** Whether the next key is decided already: it follows a prefix, or goes to the session. */
  get sentOn(): boolean {
    return this.routing.pending || this.routing.sending;
  }

  /** The command that `key` has in the element `inside`, whose own keys win over every other: the take control screen, or the annotations drawer. */
  private asked(key: string | undefined, inside: Scope | undefined): string | undefined {
    return inside && !this.sentOn ? this.keymap.command(inside, key) : undefined;
  }

  /** Whether `press`, named `key`, is left to what has the keyboard at `place`, and is nobody's here. */
  private left(press: Key, key: string | undefined, place: Place): boolean {
    return this.fields(key, place) || this.browsers(press, key);
  }

  /** Whether `key` is a text field's at `place`, whatever command has it. A prefix is itself there too, and decides the key after it. */
  private fields(key: string | undefined, place: Place): boolean {
    return place === "text" && !this.sentOn && key !== this.keymap.prefix && edits(key, this.mac);
  }

  /** Whether the browser pastes by `press`. */
  private pastes(press: Key): boolean {
    return !this.mac && pastes(press);
  }

  /** Whether `press`, named `key`, is left to the browser, which pastes by it. A prefix waits for what is pasted. */
  private browsers(press: Key, key: string | undefined): boolean {
    const { routing, keymap } = this;
    return !this.made && this.pastes(press) && !routing.sending && key !== keymap.prefix && !keymap.command("everywhere", key);
  }

  /** What becomes of `press`, which runs nothing. It was `sentOn` by what came before it, or not. */
  private goes(resolved: Unrun, press: Key, place: Place, sentOn: boolean): Does {
    if (place === "session") {
      return this.typed(resolved, press);
    }
    if (!sentOn) {
      return ON;
    }
    // A key that was sent on goes to the session from the sidebar too. One
    // that no command has goes nowhere from there (#1957 says so).
    const goes = resolved === "send" && place === "sidebar";
    return goes ? { used: true, types: sent(press, named(press, this.mac)) } : USED;
  }

  /** A key for the session that has the keyboard. xterm.js reads the key itself, but for a prefix and the key by which the browser pastes. */
  private typed(resolved: Unrun, press: Key): Does {
    if (resolved === "send_prefixed") {
      return { used: false, types: this.prefix };
    }
    const key = named(press, this.mac);
    return key === this.keymap.prefix || this.pastes(press) ? { used: true, types: sent(press, key) } : ON;
  }

  /**
   * `text` came for the session with no key press, as from an on-screen
   * keyboard. While the next key is awaited one character is that key, and
   * more are no command's.
   */
  text(text: string): Does {
    const resolved = this.routing.press(character(text));
    if (typeof resolved === "object") {
      return { used: true, ...resolved };
    }
    return resolved === "send_prefixed" ? { used: false, types: this.prefix } : ON;
  }
}
