// Draws the passkeys in Settings (resolution #1139, item 6; resolution
// #236, item 10): a line for each in the tab Passkeys, with Remove, and
// under them a name and Add a passkey. What a line says, and how a passkey
// is added and removed, is passkeys.ts's. A name is text from another
// browser: it is only ever set as text.
//
// The list is the web monitor's, told whole at every change. A line keeps
// its part of the document for as long as its passkey is listed, so the
// keyboard stays on its button when the list is told again.
//
// Nothing is asked of the web monitor while the connection is lost, and
// nothing before the page was told that it is there. A browser without
// passkeys is told so in place of the button. It still lists and removes.
import type { Passkey, Result } from "./messages";
import { NAME_MOST, named } from "./paired";
import { able } from "./passkey";
import { type Line, Passkeys, lines, summary } from "./passkeys";
import { labelled, plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the panel asks of the rest of the page. */
export type Asks = {
  /** Sends the request `type` with `fields`, and gives its number. */
  make(type: string, fields: object): number;
  /** Tells the user `text`. */
  say(text: string): void;
};

/** What the page says while a passkey is being added. */
const WAITING = "Waiting for the passkey";

/** A new element `tag` that says `text`, of the class `name`. */
function made<Tag extends keyof HTMLElementTagNameMap>(tag: Tag, text: string, name: string): HTMLElementTagNameMap[Tag] {
  const part = document.createElement(tag);
  part.textContent = text;
  part.className = name;
  return part;
}

/** The line of one passkey. */
class LinePart {
  readonly item = made("li", "", "");
  private readonly name = made("bdi", "", "name");
  private readonly added = made("span", "", "when");
  private readonly id = made("code", "", "");
  readonly remove = made("button", "Remove", "danger");

  constructor(
    private line: Line,
    passkeys: Passkeys,
  ) {
    this.remove.type = "button";
    this.remove.addEventListener("click", () => passkeys.remove(this.line));
    this.item.append(this.name, this.id, this.added, this.remove);
  }

  /** Says what `line` says now. Once the connection is `lost`, nothing is asked of the web monitor. */
  draw(line: Line, lost: boolean): void {
    this.line = line;
    plain(this.name, "passkey", line.name);
    plain(this.id, "passkey", line.id);
    this.added.textContent = `Added ${line.added}`;
    labelled(this.remove, "passkey-said", `Remove the passkey ${line.name}`, "aria-label");
    this.remove.disabled = lost;
  }
}

export class PasskeysPanel {
  private readonly heard = new AbortController();
  private readonly passkeys: Passkeys;
  private readonly parts = new Map<string, LinePart>();
  private listed: readonly Passkey[] = [];
  /** Whether there is no connection to ask on: so it is until the page is told otherwise. */
  private lost = true;
  /** Whether this browser has passkeys. */
  private readonly able = able(globalThis);

  constructor(asks: Asks) {
    const { signal } = this.heard;
    this.passkeys = new Passkeys({
      host: location.hostname,
      make: asks.make,
      create: (options, signal) => navigator.credentials.create({ publicKey: options, signal }),
      say: asks.say,
      changed: () => this.draw(),
      added: () => {
        name.value = "";
      },
    });
    const name = element("passkey-name") as HTMLInputElement;
    name.maxLength = NAME_MOST;
    const adds = () => {
      if (!this.lost) {
        this.passkeys.add(name.value);
      }
    };
    element("passkey-add").addEventListener("click", adds, { signal });
    name.addEventListener("input", () => this.draw(), { signal });
    name.addEventListener(
      "keydown",
      (event) => {
        if (event.key === "Enter" && !event.isComposing) {
          event.preventDefault();
          adds();
        }
      },
      { signal },
    );
    this.draw();
  }

  /** Opens the tab, as a press of it does, with the keyboard on the name of a new passkey. */
  opens(): void {
    element("tab-passkeys").click();
    element("passkey-name").focus();
  }

  /** The web monitor told the passkeys. */
  lists(passkeys: readonly Passkey[]): void {
    this.listed = passkeys;
    this.draw();
  }

  /** The connection is `lost`, or there again. While it is lost the list is the last that was told, and nothing is asked. */
  loses(lost: boolean): void {
    this.lost = lost;
    if (lost) {
      // It draws the panel anew.
      this.passkeys.loses();
    } else {
      this.draw();
    }
  }

  /** The web monitor answered a request, which may be one of the panel's. */
  answered(result: Result): void {
    this.passkeys.answered(result);
  }

  /** Discards the list and what was under way, and hears nothing more. */
  close(): void {
    this.heard.abort();
    this.listed = [];
    this.lost = true;
    this.passkeys.loses();
    (element("passkey-name") as HTMLInputElement).value = "";
    element("passkeys-summary").textContent = "";
  }

  private draw(): void {
    const listed = lines(this.listed);
    const list = element("passkeys");
    // Two passkeys may share a passkey ID: each has a line.
    const keys = listed.map(({ id }, at) => `${id} ${listed.slice(0, at).filter((line) => line.id === id).length}`);
    for (const [key, { item }] of this.parts) {
      if (!keys.includes(key)) {
        if (item.contains(document.activeElement)) {
          // The keyboard stays in the panel when its line goes.
          element("tab-passkeys").focus();
        }
        item.remove();
        this.parts.delete(key);
      }
    }
    listed.forEach((line, at) => {
      const part = this.parts.get(keys[at]) ?? new LinePart(line, this.passkeys);
      this.parts.set(keys[at], part);
      part.draw(line, this.lost);
      // In the order they were added, which is the web monitor's. A line
      // that is in its place is not moved: it would lose the keyboard.
      if (list.children[at] !== part.item) {
        list.insertBefore(part.item, list.children[at] ?? null);
      }
    });
    const says = summary(listed.length);
    // A screen reader is told when it changes, and not when it is told again.
    if (element("passkeys-summary").textContent !== says) {
      element("passkeys-summary").textContent = says;
    }
    this.adding();
  }

  /** Draws the name and the button of a new passkey, which are off while one is added and while nothing can be asked. */
  private adding(): void {
    const { adding } = this.passkeys;
    const name = element("passkey-name") as HTMLInputElement;
    const add = element("passkey-add") as HTMLButtonElement;
    element("passkey-adding").hidden = !this.able;
    element("passkeys-unable").hidden = this.able;
    const waits = element("passkey-waits");
    if (waits.textContent !== (adding ? WAITING : "")) {
      waits.textContent = adding ? WAITING : "";
    }
    const off = this.lost || adding;
    if (off && [name, add].includes(document.activeElement as HTMLInputElement)) {
      // A control that is disabled does not keep the keyboard.
      element("tab-passkeys").focus();
    }
    name.disabled = off;
    add.disabled = off || named(name.value) === "";
  }
}
