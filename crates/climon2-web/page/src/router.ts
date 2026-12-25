// Brings each key press of the web view, and each text that comes without
// one, to the routing (routing.ts), and says what becomes of it: whether the
// browser and the part of the page with the keyboard get the key, which
// command runs, and what the session is sent for it.
//
// A key that is a command's own, or a prefix, is used up here. Neither the
// session nor the browser hears of it, also when the command cannot run now.
// Every other key goes on: to xterm.js, which sends it to the session, or to
// the part of the page that has the keyboard.
//
// To run a command from elsewhere than the keyboard, nothing here is needed.
// A key that is no key press, as one of the key row (#1393), joins `press`
// with an event of its own making, so that a prefix and the key modes hold
// for it too.
import { character, counts, named, sent } from "./keys";
import type { Bindings } from "./messages";
import { Keymap, type Mode, type Resolved, Routing } from "./routing";
import { type Key, pastes } from "./typing";

/** Where the keyboard is: in the session's terminal, in the sidebar, or anywhere else on the page. */
export type Place = "session" | "sidebar" | "elsewhere";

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

/** No key is anybody's before the web monitor has told the table. */
const NOTHING = { prefix: "", commands: [] };

export class Router {
  private keymap = new Keymap(NOTHING);
  private readonly routing: Routing;
  /** The table that the keys go by. */
  private bindings: Bindings | undefined;
  /** What the keys were for at the last look: a session, what covers it and who controls it. */
  private target = "";
  /** Whether the key that is held down was used up. */
  private used = false;

  constructor(
    mode: Mode,
    private readonly mac: boolean,
  ) {
    this.routing = new Routing(this.keymap, mode);
  }

  /** The keys go by `bindings` and `mode` from now on, and are for `target`. A prefix that waited for another one is dropped. */
  at(bindings: Bindings | undefined, mode: Mode, target: string): void {
    if (bindings !== this.bindings) {
      this.bindings = bindings;
      this.keymap = new Keymap(bindings ?? NOTHING);
      this.routing.rebind(this.keymap);
    }
    this.routing.switch(mode);
    if (target !== this.target) {
      this.target = target;
      this.routing.retarget();
    }
  }

  /** Whether a prefix waits for the key after it. */
  get waits(): boolean {
    return this.routing.pending;
  }

  /** What the prefix sends. */
  get prefix(): string {
    return sent({ key: "" }, this.keymap.prefix);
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
   * `press` was made with the keyboard at `place`, while the take control
   * screen is `asking` or not. A key that is held down does nothing more,
   * unless it is typed.
   */
  press(press: Key & Pick<KeyboardEvent, "repeat">, place: Place, asking: boolean): Does {
    if (!counts(press)) {
      return ON;
    }
    if (press.repeat) {
      return this.used ? USED : ON;
    }
    const does = this.does(press, place, asking);
    this.used = does.used;
    return does;
  }

  private does(press: Key, place: Place, asking: boolean): Does {
    const { routing, keymap, mac } = this;
    const key = named(press, mac);
    const sentOn = routing.pending || routing.sending;
    const own = asking && !sentOn ? keymap.command("placeholder", key) : undefined;
    if (own !== undefined) {
      return { used: true, run: own };
    }
    const paste = !mac && pastes(press);
    if (paste && !routing.sending && key !== keymap.prefix && !keymap.command("everywhere", key)) {
      // The browser pastes by it. A prefix waits for what is pasted.
      return ON;
    }
    const resolved = routing.press(key);
    if (resolved === "wait") {
      return USED;
    }
    if (typeof resolved === "object") {
      return { used: true, ...resolved };
    }
    if (place === "session") {
      return this.typed(resolved, key, paste);
    }
    if (!sentOn) {
      return ON;
    }
    // A key that was sent on goes to the session from the sidebar too. One
    // that no command has goes nowhere from there (#1957 says so).
    const goes = resolved === "send" && place === "sidebar";
    return goes ? { used: true, types: sent(press, key) } : USED;
  }

  /** A key for the session that has the keyboard. xterm.js reads the key itself, but for a prefix and the key by which the browser pastes. */
  private typed(resolved: Exclude<Resolved, object>, key: string | undefined, paste: boolean): Does {
    if (resolved === "send_prefixed") {
      return { used: false, types: this.prefix };
    }
    return key === this.keymap.prefix || paste ? { used: true, types: sent({ key: "" }, key) } : ON;
  }

  /**
   * `text` came for the session with no key press, as from an on-screen
   * keyboard. While the next key is awaited one character is that key, and
   * more are no command's.
   */
  text(text: string): Does {
    const { routing } = this;
    if (!routing.pending && !routing.sending) {
      return ON;
    }
    const resolved = routing.press(character(text));
    if (typeof resolved === "object") {
      return { used: true, ...resolved };
    }
    return resolved === "send_prefixed" ? { used: false, types: this.prefix } : ON;
  }
}
