// Draws the paired browsers in Settings (resolution #1139, item 8): a card
// for each in the tab Paired browsers, which opens to its facts and to
// Rename, Turn notifications off and Revoke, and in the tab This browser the name of this one with
// Rename, Add a passkey and Forget this browser. Add a passkey leads to the
// tab Passkeys, where one is named and added (passkeys-panel.ts). What a card says, and how a name is
// cleaned, is paired.ts's. A name is text from another browser: it is only
// ever set as text.
//
// A card turns its browser's notifications off and never on (resolution
// #927, item 23): only the browser itself turns them on, in its own tab
// Notifications. The button is there only while they are on.
//
// The list is the web monitor's, told whole at every change. A card that is
// open, or whose name is being typed, stays so when the list is told again:
// each card keeps its part of the document for as long as its browser is
// listed.
import type { Browser, Setup } from "./messages";
import { type Card, NAME_MOST, cards, named, summary } from "./paired";
import { filled, plain, undirected } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the panel asks of the rest of the page. */
export type Asks = {
  /** Sends the request `type` with `fields`. `done` is what the user is told once it is done, if anything. */
  ask(type: string, fields: object, done?: string): void;
  /** The user has this browser forget its key. */
  forget(): void;
  /** The user wants to add a passkey. */
  passkey(): void;
};

/** A new element `tag` that says `text`, of the class `name` if one is given. */
function made<Tag extends keyof HTMLElementTagNameMap>(tag: Tag, text = "", name = ""): HTMLElementTagNameMap[Tag] {
  const part = document.createElement(tag);
  part.textContent = text;
  part.className = name;
  return part;
}

/** A new button that says `text` and does `press`. */
function button(text: string, press: () => void, name = ""): HTMLButtonElement {
  const part = made("button", text, name);
  part.type = "button";
  part.addEventListener("click", press);
  return part;
}

/** Rename: a button that opens a field for the new name, with Save and Cancel beside it. */
class Renaming {
  private readonly open: HTMLButtonElement;
  private readonly form = made("span", "", "renaming");
  private readonly field = made("input");
  private readonly save: HTMLButtonElement;
  private lost = false;

  /** `current` gives the name as it is, and `rename` asks for a new one, which is cleaned. */
  constructor(current: () => string, rename: (name: string) => void) {
    const { field, form } = this;
    const shows = (editing: boolean) => {
      form.hidden = !editing;
      this.open.hidden = editing;
      (editing ? field : this.open).focus();
    };
    const saves = () => {
      const name = named(field.value);
      if (name !== "" && !this.lost) {
        rename(name);
        shows(false);
      }
    };
    this.open = button("Rename", () => {
      filled(field, "browser-field", current());
      this.draw();
      shows(true);
      field.select();
    });
    this.save = button("Save", saves);
    field.type = "text";
    field.maxLength = NAME_MOST;
    field.autocomplete = "off";
    field.setAttribute("autocorrect", "off");
    field.setAttribute("autocapitalize", "off");
    field.spellcheck = false;
    field.setAttribute("aria-label", "New name");
    field.addEventListener("input", () => this.draw());
    field.addEventListener("keydown", (event) => {
      if (event.isComposing) {
        return;
      }
      if (event.key === "Enter") {
        // Nothing more comes of this press: the button that gets the keyboard is not pressed by it.
        event.preventDefault();
        saves();
      } else if (event.key === "Escape") {
        // It abandons the new name, and the panel stays open.
        event.stopPropagation();
        shows(false);
      }
    });
    form.hidden = true;
    form.append(field, this.save, button("Cancel", () => shows(false)));
  }

  /** The button and the field, to stand side by side. */
  get parts(): HTMLElement[] {
    return [this.open, this.form];
  }

  /** The connection is `lost` or not: nothing is asked for while it is. */
  loses(lost: boolean): void {
    this.lost = lost;
    this.draw();
  }

  private draw(): void {
    this.save.disabled = this.lost || named(this.field.value) === "";
  }
}

/** How many cards were made, so that each has names of its own in the document. */
let numbered = 0;

/** The card of one paired browser. */
class CardPart {
  readonly item = made("li");
  private readonly head = made("button", "", "card");
  private readonly name = made("bdi", "", "name");
  private readonly own = made("span", "This browser", "tag");
  private readonly connected = made("span", "", "tag");
  private readonly body = made("div", "", "card-body");
  private readonly values: HTMLElement[] = [];
  private readonly renaming: Renaming;
  private readonly cut: HTMLButtonElement;
  private readonly mute: HTMLButtonElement;
  private card: Card;

  constructor(card: Card, asks: Asks) {
    this.card = card;
    numbered += 1;
    const { head, body } = this;
    body.id = `browser-card-${numbered}`;
    body.hidden = true;
    head.type = "button";
    head.setAttribute("aria-expanded", "false");
    head.setAttribute("aria-controls", body.id);
    head.addEventListener("click", () => {
      body.hidden = !body.hidden;
      head.setAttribute("aria-expanded", `${!body.hidden}`);
    });
    head.append(this.name, this.own, this.connected);
    const facts = made("dl", "", "facts");
    for (const fact of ["Browser ID", "Connection", "Paired", "Last used", "Notifications", "Address"]) {
      const value = made("dd");
      this.values.push(value);
      facts.append(made("dt", fact), value);
    }
    this.renaming = new Renaming(
      () => this.card.name,
      (name) => asks.ask("browser_rename", { browser: this.card.id, name }, `The browser is now named ${undirected(name)}.`),
    );
    // This browser is cut off by forgetting it, which deletes its key too.
    this.cut = card.own
      ? button("Forget this browser", () => asks.forget(), "danger")
      : button("Revoke", () => asks.ask("browser_revoke", { browser: this.card.id }), "danger");
    this.mute = button("Turn notifications off", () => {
      if (body.contains(document.activeElement)) {
        // The button goes once they are off: the keyboard stays on the card.
        head.focus();
      }
      asks.ask("browser_mute", { browser: this.card.id }, `Notifications are off in ${undirected(this.card.name)}.`);
    });
    const acts = made("div", "", "acts");
    const passkey = card.own ? [button("Add a passkey", () => asks.passkey())] : [];
    acts.append(...this.renaming.parts, this.mute, ...passkey, this.cut);
    body.append(facts, acts);
    this.item.append(head, body);
  }

  /** Says what `card` says now. Once the connection is `lost`, nothing is asked of the web monitor. */
  draw(card: Card, lost: boolean): void {
    this.card = card;
    plain(this.name, "browser-card", card.name);
    this.own.hidden = !card.own;
    this.connected.textContent = card.connected ? "Connected" : "Not connected";
    this.connected.classList.toggle("on", card.connected);
    const said = [card.id, card.connection, card.paired, card.used, card.notifications, card.address];
    this.values.forEach((value, at) => {
      plain(value, "browser-card", said[at]);
    });
    this.renaming.loses(lost);
    this.mute.hidden = !card.notified;
    this.mute.disabled = lost;
    // Forgetting deletes the key in this browser, which needs no connection.
    this.cut.disabled = lost && !card.own;
  }
}

export class BrowsersPanel {
  private readonly heard = new AbortController();
  private readonly parts = new Map<string, CardPart>();
  private readonly renaming: Renaming;
  private browsers: readonly Browser[] = [];
  private lost = false;
  /** The name of this browser, as the list has it. */
  private name = "";

  /** `setup` gives what the web monitor told of this browser. */
  constructor(
    private readonly asks: Asks,
    private readonly setup: () => Setup,
  ) {
    const { signal } = this.heard;
    this.renaming = new Renaming(
      () => this.name,
      (name) => asks.ask("browser_rename", { browser: setup().browser, name }, `The browser is now named ${undirected(name)}.`),
    );
    const forget = button("Forget this browser", () => asks.forget(), "danger");
    // By these names the two are found in the tab This browser.
    this.renaming.parts[0].id = "browser-rename";
    forget.id = "browser-forget";
    const passkey = button("Add a passkey", () => asks.passkey());
    passkey.id = "browser-passkey";
    element("browser-acts").replaceChildren(...this.renaming.parts, passkey, forget);
    const start = () => asks.ask("pairing_start", { address: setup().address });
    element("pair-browser").addEventListener("click", start, { signal });
  }

  /** The web monitor told the paired browsers. */
  lists(browsers: readonly Browser[]): void {
    this.browsers = browsers;
    this.draw();
  }

  /** The connection is `lost`, or there again. While it is lost the list is the last that was told, and nothing is asked. */
  loses(lost: boolean): void {
    this.lost = lost;
    this.draw();
  }

  /** Discards the list, and hears nothing more. */
  close(): void {
    this.heard.abort();
    this.browsers = [];
    this.draw();
    element("browser-acts").replaceChildren();
    element("browsers-summary").textContent = "";
    (element("pair-browser") as HTMLButtonElement).disabled = false;
  }

  private draw(): void {
    const { browser, address } = this.setup();
    const listed = cards(this.browsers, { browser, address });
    const list = element("browsers");
    const keys = new Set(listed.map(({ key }) => key));
    for (const [key, { item }] of this.parts) {
      if (!keys.has(key)) {
        if (item.contains(document.activeElement)) {
          // The keyboard stays in the panel when its card goes.
          element("tab-paired-browsers").focus();
        }
        item.remove();
        this.parts.delete(key);
      }
    }
    listed.forEach((card, at) => {
      const part = this.parts.get(card.key) ?? new CardPart(card, this.asks);
      this.parts.set(card.key, part);
      part.draw(card, this.lost);
      // In the order of pairing, which is the web monitor's. A card that is
      // in its place is not moved: it would lose the keyboard.
      if (list.children[at] !== part.item) {
        list.insertBefore(part.item, list.children[at] ?? null);
      }
    });
    this.name = listed.find((card) => card.own)?.name ?? "";
    plain(element("browser-name"), "browser-own", this.name);
    this.renaming.loses(this.lost);
    (element("pair-browser") as HTMLButtonElement).disabled = this.lost;
    const says = summary(listed);
    // A screen reader is told when it changes, and not when it is told again.
    if (element("browsers-summary").textContent !== says) {
      element("browsers-summary").textContent = says;
    }
  }
}
