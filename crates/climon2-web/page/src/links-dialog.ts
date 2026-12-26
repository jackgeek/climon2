// Draws the links dialog and the confirmation of a Forget, and hears their
// buttons, fields and keys (linking.ts decides what they do). The relays are
// a table in the wide layout and cards in the phone layout, which is the
// stylesheet's (links-dialog.css): the highlighted relay is the one that is
// expanded, with its fingerprint, why its link is down, and its commands as
// buttons.
//
// What a relay supplied, its name, address and version, and what the web
// monitor says of it, is only ever set as the text of an element.
//
// The PIN is in its field and nowhere else. The field shows a mark for each
// digit and has nothing that shows the digits. It is no part of a form that
// a browser submits, so that no browser keeps it or offers it again, and it
// is emptied when its form closes, when the pairing succeeds, when the
// dialog closes and when the connection is lost.
import { step } from "./browsing";
import { aimed } from "./delete";
import { named } from "./keys";
import { Linking, type Send } from "./linking";
import { painted } from "./list";
import type { Bindings, Relay, RelayCommand, Result } from "./messages";
import { RELAY, focused } from "./relay-commands";
import { pressedIn } from "./pressed";
import { Keymap } from "./routing";
import { filled, plain, undirected } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;
const field = (id: string) => element(id) as HTMLInputElement;

/** What the dialog asks of the view. */
export type Around = {
  /** Asks the web monitor for a request: its number, or nothing while the connection is lost, which the user is told. */
  asks: Send;
  /** What the dialog shows, or whether its confirmation is open, may be another thing now. */
  changed(): void;
  /** Closes the confirmation, which is on top. */
  close(): void;
};

/** What the web monitor told that the dialog shows. */
export type Shown = { relays: Relay[]; unfollowed: boolean; lost: boolean; bindings: Bindings | undefined };

/** The button of each relay command of the highlighted relay. */
const BUTTONS: [RelayCommand, string][] = [
  ["pair_again", "links-pair-again"],
  ["edit", "links-edit"],
  ["disconnect", "links-disconnect"],
  ["reconnect", "links-reconnect"],
  ["forget", "links-forget"],
];

/** The cells of a relay, each with what the phone layout calls it. */
const CELLS: [keyof Relay & string, string][] = [
  ["name", ""],
  ["label", ""],
  ["version", "Version"],
  ["address", "Address"],
  ["last_linked", "Last linked"],
];

/** What each form is called, what it says, what its button says, and which of its fields it has. */
const FORMS = {
  pair: { title: "Pair with a relay", does: "Pair", fields: ["address", "pin"] },
  naming: { title: "Name the relay", does: "Keep name", fields: ["name"] },
  edit: { title: "Edit the relay", does: "Save", fields: ["name", "address"] },
};
const FIELDS = ["name", "address", "pin"];
/** Where the arrow keys go along the buttons under the relays. */
const ALONG: Record<string, number | undefined> = { ArrowLeft: -1, ArrowRight: 1 };
/** The button that closes the dialog. */
const CLOSE = "close-links";

/** The row of a relay that the list did not have, still empty. */
function made(relay: string): HTMLElement {
  const item = document.createElement("li");
  const button = document.createElement("button");
  button.type = "button";
  button.className = "relay";
  button.dataset.relay = relay;
  for (const [name, label] of CELLS) {
    const cell = document.createElement("span");
    cell.className = name;
    cell.dataset.label = label;
    // Each text keeps its writing direction to itself.
    const text = document.createElement("bdi");
    cell.append(text);
    button.append(cell);
  }
  item.append(button);
  return item;
}

/** The button of the row `item`. */
const pressable = (item: Element) => item.querySelector<HTMLElement>("[data-relay]");

/** The rows of `relays`: the ones that `rows` has, changed in place, and new ones for the others. */
function drawn(rows: HTMLElement, relays: Relay[], highlighted: string | null): HTMLElement[] {
  const had = new Map([...rows.children].map((item) => [pressable(item)?.dataset.relay, item as HTMLElement]));
  return relays.map((relay) => {
    const item = had.get(relay.relay) ?? made(relay.relay);
    pressable(item)?.setAttribute("aria-expanded", `${relay.relay === highlighted}`);
    for (const [at, text] of item.querySelectorAll<HTMLElement>("[data-relay] bdi").entries()) {
      const [name] = CELLS[at];
      plain(text, "links-row", relay[name] as string | null);
      if (name === "label") {
        painted(text, relay.state === "linked" ? "running" : relay.state);
      }
    }
    return item;
  });
}

export class LinksDialog {
  private readonly linking: Linking;
  /** The relays and the highlight as the list was drawn. */
  private listed = "";
  /** The key of the relay whose details and commands are drawn. */
  private detailed: string | null = null;
  /** The form whose fields were filled. */
  private filled: unknown;
  private keymap: Keymap | undefined;
  private lost = false;

  constructor(
    private readonly around: Around,
    private readonly mac: boolean,
    signal: AbortSignal,
  ) {
    this.linking = new Linking(around.asks, []);
    const { linking } = this;
    const hears = (id: string, type: string, does: (event: Event) => void) =>
      element(id).addEventListener(
        type,
        (event) => {
          does(event);
          around.changed();
        },
        { signal },
      );
    hears("links-rows", "click", ({ target }) => {
      const relay = (target as Element).closest<HTMLElement>("[data-relay]")?.dataset.relay;
      linking.highlights(relay ?? "");
    });
    // What is drawn stands still under a press, and may be out of date by its
    // click: a button does nothing to another relay than it was drawn for, and
    // nothing once the connection is lost.
    hears("links-pair", "click", () => !this.lost && linking.runs("pair"));
    for (const [command, id] of BUTTONS) {
      hears(id, "click", () => !this.lost && this.detailed === linking.highlighted && linking.runs(command));
    }
    hears("links-cancel", "click", () => linking.cancels());
    hears("links-submit", "click", () => this.submits());
    hears("links-panel", "keydown", (event) => this.key(event as KeyboardEvent));
    hears("forget-confirm", "click", () => linking.forgets());
    element("forget-cancel").addEventListener("click", () => around.close(), { signal });
    element("forget-panel").addEventListener(
      "keydown",
      (event) => {
        const to = aimed(event, "forget");
        if (to) {
          event.preventDefault();
          element(to).focus();
        }
      },
      { signal },
    );
    if (!CSS.supports("-webkit-text-security", "disc")) {
      // The digits are never shown: where the stylesheet cannot mask them, the browser does.
      field("links-pin").type = "password";
    }
  }

  /** The dialog opens, on the relay called `name` if one is. */
  opens(name?: string): void {
    this.linking.opens(name);
  }

  /**
   * The dialog, if it did open, is for the relay command `command` that was
   * chosen in the palette, if one was. Pair opens its form for a new relay.
   * Any other has the keyboard on its button, or on Close where the
   * highlighted relay has none: nothing is done to a relay until the user
   * presses it there.
   */
  aims(command: RelayCommand | undefined): void {
    const { linking } = this;
    if (!command || element("links-panel").hidden) {
      return;
    }
    if (command === "pair" && !this.lost) {
      linking.runs("pair");
      this.around.changed();
      return;
    }
    const on = focused(command, linking.relay?.commands, this.lost);
    element(BUTTONS.find(([one]) => one === on)?.[1] ?? CLOSE).focus();
  }

  /** Whether a form is open over the list: a tap outside the dialog does nothing then. */
  get typing(): boolean {
    return this.linking.form !== undefined && !this.asks;
  }

  /** Whether the confirmation of a Forget is to be open. */
  get asks(): boolean {
    return this.linking.form?.kind === "forget";
  }

  /** The confirmation is closed unanswered. */
  cancels(): void {
    this.linking.cancels();
  }

  /** The web monitor answered a request. */
  answered(result: Result): void {
    this.linking.answered(result);
  }

  /** The user submits the open form. */
  private submits(): void {
    const { linking } = this;
    const [name, address, pin] = FIELDS.map((one) => field(`links-${one}`).value);
    if (linking.form?.kind === "pair") {
      linking.submits(address, pin);
    } else {
      linking.saves(name, address);
    }
  }

  /** A key was pressed in the dialog. */
  private key(event: KeyboardEvent): void {
    const { linking } = this;
    const { key } = event;
    if (this.typing) {
      if (key === "Escape" || (key === "Enter" && event.target instanceof HTMLInputElement)) {
        // The form's alone: Escape closes it, and not the dialog.
        event.preventDefault();
        event.stopPropagation();
        (key === "Escape" ? () => linking.cancels() : () => this.submits())();
      }
      return;
    }
    this.along(event);
    const by = step(event, 1);
    const command = RELAY[this.keymap?.command("links_dialog", named(event, this.mac)) ?? ""];
    if (by !== undefined) {
      event.preventDefault();
      linking.steps(by);
    } else if (command && !this.lost) {
      event.preventDefault();
      linking.keyed(command);
    }
  }

  /** Left or Right on a button goes to the one beside it, as in a terminal monitor. */
  private along(event: KeyboardEvent): void {
    const by = ALONG[event.key];
    const all = [...BUTTONS.map(([, id]) => id), "links-pair"].map((id) => element(id) as HTMLButtonElement);
    const buttons = all.filter((button) => !button.disabled && button.getClientRects().length > 0);
    const at = buttons.indexOf(event.target as HTMLButtonElement);
    if (by !== undefined && at >= 0 && !(event.ctrlKey || event.altKey || event.metaKey || event.shiftKey)) {
      event.preventDefault();
      buttons[(at + by + buttons.length) % buttons.length].focus();
    }
  }

  /**
   * Shows the relays of `shown` and the open form, or nothing where the
   * dialog is not `open`. Once the connection is lost it can be read, and
   * nothing can be asked for.
   */
  draw(open: boolean, shown: Shown): void {
    const { relays, lost, bindings } = shown;
    const { linking } = this;
    this.keymap = bindings && new Keymap(bindings);
    linking.told(relays);
    if (lost && !this.lost) {
      linking.lost();
    }
    this.lost = lost;
    if (!open) {
      linking.cancels();
    }
    // All that can move a row or a button waits for a press to end.
    pressedIn(element("links-list")).moves(() => this.lists(shown));
    this.forms(lost);
    const forgetting = linking.form?.kind === "forget" ? linking.form : undefined;
    plain(element("forget-name"), "forget", forgetting?.name);
    this.disables("forget-confirm", lost, "forget-cancel");
  }

  /** Draws the list: what it says, the relays, and the highlighted one with its details and commands. The relays are left alone while they are the same. */
  private lists({ relays, unfollowed, lost }: Shown): void {
    const { highlighted, said } = this.linking;
    element("links-unfollowed").hidden = !unfollowed;
    element("links-empty").hidden = relays.length > 0;
    element("links-heads").hidden = relays.length === 0;
    plain(element("links-said"), "links-said", said);
    this.detailed = highlighted;
    const relay = relays.find((one) => one.relay === highlighted);
    // The button of a command keeps the keyboard as the list is drawn around it. One that goes with its command gives it to Close.
    const held = BUTTONS.map(([, id]) => element(id)).find((button) => button === document.activeElement);
    const now = JSON.stringify([relays, highlighted]);
    if (now !== this.listed) {
      this.listed = now;
      const more = element("links-more");
      const focused = (document.activeElement as HTMLElement | null)?.dataset.relay;
      const rows = element("links-rows");
      const items = drawn(rows, relays, highlighted);
      rows.replaceChildren(...items);
      (items[relays.indexOf(relay as Relay)] ?? element("links-list")).append(more);
      more.hidden = !relay;
      plain(element("links-fingerprint"), "links-detail", relay?.fingerprint);
      plain(element("links-paired"), "links-detail", relay?.paired);
      plain(element("links-reason"), "links-detail", relay?.reason);
      const again = items.map(pressable);
      again.find((button) => focused !== undefined && button?.dataset.relay === focused)?.focus();
    }
    for (const [command, id] of BUTTONS) {
      element(id).hidden = !relay?.commands.includes(command);
      this.disables(id, lost, "links-pair");
    }
    this.disables("links-pair", lost, CLOSE);
    (held?.hidden ? element(CLOSE) : held)?.focus();
  }

  /** Draws the open form over the list, and gives it the keyboard as it opens. */
  private forms(lost: boolean): void {
    const { linking } = this;
    const form = this.typing ? linking.form : undefined;
    const kind = form?.kind as keyof typeof FORMS | undefined;
    const has = kind ? FORMS[kind] : undefined;
    const pin = field("links-pin");
    element("links-list").hidden = form !== undefined;
    element("links-form").hidden = form === undefined;
    element("links-title").textContent = has?.title ?? "Monitor links";
    for (const one of FIELDS) {
      element(`links-${one}-row`).hidden = !has?.fields.includes(one);
    }
    const again = form?.kind === "pair" && form.relay !== null;
    element("links-address-row").hidden ||= again;
    plain(element("links-form-says"), "links-said", says(form, linking.pairs));
    plain(element("links-error"), "links-said", linking.error);
    element("links-submit").textContent = has?.does ?? "";
    if (lost || form?.kind !== "pair") {
      pin.value = "";
    }
    // No PIN is typed that cannot be sent.
    pin.disabled = lost;
    this.disables("links-submit", lost || linking.pairs, "links-cancel");
    if (form !== this.filled) {
      const was = this.filled !== undefined;
      this.filled = form;
      this.fills(form, was);
    }
  }

  /** Fills the fields for `form`, which has just opened, and gives its first one the keyboard, or the list as a form closes. */
  private fills(form: Linking["form"], was: boolean): void {
    const of = form as { name?: string; suggested?: string; address?: string } | undefined;
    filled(field("links-name"), "links-field", of?.suggested ?? of?.name);
    filled(field("links-address"), "links-field", of?.address);
    field("links-pin").value = "";
    const first = FIELDS.map((one) => field(`links-${one}`)).find((one) => one.getClientRects().length > 0);
    if (first) {
      first.focus();
      first.select();
    } else if (was && !element("links-panel").hidden) {
      (element("links-rows").querySelector<HTMLElement>("[aria-expanded=true]") ?? element("links-pair")).focus();
    }
  }

  /** Has the button `id` disabled or not. One that is disabled does not keep the keyboard, which goes to `other`. */
  private disables(id: string, disabled: boolean, other: string): void {
    const button = element(id) as HTMLButtonElement;
    if (disabled && document.activeElement === button) {
      element(other).focus();
    }
    button.disabled = disabled;
  }
}

/** What the open form says above its fields. */
function says(form: Linking["form"], pairs: boolean): string {
  if (form?.kind === "naming") {
    return `Paired. Suggested name: ${undirected(form.suggested)}. Its key fingerprint is ${undirected(form.fingerprint)}: compare it with the relay's screen.`;
  }
  if (form?.kind === "pair" && pairs) {
    return `Pairing with the relay at ${undirected(form.address)}...`;
  }
  return form?.kind === "pair" && form.relay !== null ? `Pair again with the relay at ${undirected(form.address)}.` : "";
}
