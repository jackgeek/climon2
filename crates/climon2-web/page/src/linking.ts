// The links dialog of a web view (WLINK-03 and WLINK-04 of the web monitor
// acceptance documents; resolution #1135, "The links dialog"; links-dialog.md
// of the terminal monitor): which relay is highlighted, which form is open
// over the list, what the web monitor is asked for and what the user is told
// of its answer. links-dialog.ts draws it.
//
// A PIN is never kept here. `pairs` is given it as it is submitted, hands it
// to the request, and keeps nothing of it: the one place that holds it is the
// field of the form, which the drawing part empties.
//
// A relay is told from another by its key and never by its name. A form
// stays with the relay that it was opened for, and closes with a message
// when that relay is forgotten from elsewhere. A request is sent once and
// never again: what a lost connection did not answer is not asked for later.
// A pairing that was submitted goes on in the web monitor whether or not this
// web view stays.
import type { Linked, Relay, RelayCommand, Result } from "./messages";
import { undirected } from "./supplied";

/** What the dialog needs of a relay. */
export type Listed = Pick<Relay, "relay" | "name" | "address" | "commands">;

/** The form that is open over the list of relays. */
export type Form =
  | { kind: "pair"; relay: string | null; address: string }
  | { kind: "naming"; relay: string; name: string; suggested: string; fingerprint: string }
  | { kind: "edit"; relay: string; name: string; address: string }
  | { kind: "forget"; relay: string; name: string };

/** Asks the web monitor for a request of `type` with `fields`: its number, or nothing while the connection is lost, which the user is told. */
export type Send = (type: string, fields: Record<string, string | null>) => number | undefined;

/** The texts of the terminal monitor's dialog, which the web monitor says too. */
export const NO_ADDRESS = "type the address that reaches the relay";
export const NOT_A_PIN = "a PIN is 8 digits; hyphens and spaces are ignored";
export const FORGOTTEN = "this relay is no longer remembered";
/** What a pairing says while it runs, whose connection was then lost. */
export const UNHEARD = "The connection was lost. If the pairing succeeds, the relay appears in the list.";

/** What says that a name or an address is longer than a request may hold. */
export const TOO_LONG = "that is too long: at most 255 bytes";
/** The most bytes of a name or an address in a request. */
const TYPED_MOST = 255;

/** Why what was typed cannot be asked for, if one of `typed` is too long. */
function long(...typed: string[]): string | undefined {
  const bytes = typed.map((one) => new TextEncoder().encode(one).length);
  return Math.max(...bytes) > TYPED_MOST ? TOO_LONG : undefined;
}

/** What a refusal says where the web monitor gave no text, by the protocol's codes. */
const REFUSED: Record<string, string | undefined> = {
  busy: "a pairing is already under way",
  gone: FORGOTTEN,
};

/** The requests of the commands that are asked for at once, without a form. */
const AT_ONCE: Partial<Record<RelayCommand, string>> = {
  disconnect: "relay_disconnect",
  reconnect: "relay_reconnect",
};

/** The digits of a PIN as typed, where it is one: eight, with hyphens and spaces ignored. */
function digits(pin: string): string | undefined {
  const typed = pin.replace(/[- ]/gu, "");
  return /^[0-9]{8}$/u.test(typed) ? typed : undefined;
}

/** Why a pairing with the address `to` and the PIN digits `typed` cannot be asked for, if it cannot. */
function unfit(to: string, typed: string | undefined): string | undefined {
  if (to === "") {
    return NO_ADDRESS;
  }
  return typed === undefined ? NOT_A_PIN : long(to);
}

/** `now` where it differs from what the form opened with, as the request has a field that is to stay as it is. */
const changed = (now: string, opened: string): string | null => (now === opened ? null : now);

export class Linking {
  /** The key of the highlighted relay. */
  highlighted: string | null = null;
  /** The open form. */
  form: Form | undefined;
  /** What the open form says went wrong. */
  error: string | undefined;
  /** What the list says of the last thing that was asked for. */
  said: string | undefined;
  /** The number of the pairing that this web view submitted, and that is not answered. */
  private pairing: number | undefined;
  /** What each other request that is not answered was, and whether its form waits for it. One that could not be sent has no number, and nothing answers it. */
  private readonly waiting = new Map<number | undefined, Form | undefined>();

  /** `relays` are the relays that are listed as the dialog is made. */
  constructor(
    private readonly send: Send,
    private relays: readonly Listed[],
  ) {}

  /** Whether a pairing that this web view submitted runs. */
  get pairs(): boolean {
    return this.pairing !== undefined;
  }

  /** The relay that is highlighted, if one is. */
  get relay(): Listed | undefined {
    return this.relays.find(({ relay }) => relay === this.highlighted);
  }

  /** The dialog opens, on the relay called `name` if one is, with no form and nothing said. */
  opens(name?: string): void {
    this.form = undefined;
    this.error = undefined;
    this.said = undefined;
    this.highlighted = this.relays.find((relay) => relay.name === name)?.relay ?? this.highlighted;
  }

  /** The relays are `relays` now. A form whose relay is gone closes, and says so. */
  told(relays: readonly Listed[]): void {
    this.relays = relays;
    this.highlighted = (this.relay ?? relays[0])?.relay ?? null;
    if (this.orphaned) {
      this.cancels();
      this.said = FORGOTTEN;
    }
  }

  /** Whether the open form is of a relay that is listed no more. */
  private get orphaned(): boolean {
    const of = this.form?.relay;
    return typeof of === "string" && this.relays.every(({ relay }) => relay !== of);
  }

  /** The user highlights the relay `relay`. */
  highlights(relay: string): void {
    if (this.relays.some((one) => one.relay === relay)) {
      this.highlighted = relay;
    }
  }

  /** The user moves the highlight `by` relays, which stops at either end. */
  steps(by: number): void {
    const at = this.relays.findIndex(({ relay }) => relay === this.highlighted);
    const to = Math.min(Math.max(at + by, 0), this.relays.length - 1);
    this.highlighted = this.relays[to]?.relay ?? null;
  }

  /**
   * The user runs the relay command `command`. `pair` is a pairing with a
   * new relay, whichever is highlighted. Any other is for the highlighted
   * relay, and does nothing unless the web monitor says that it applies now.
   */
  runs(command: RelayCommand): void {
    if (this.form) {
      return;
    }
    const { relay } = this;
    this.error = undefined;
    if (command === "pair") {
      this.form = { kind: "pair", relay: null, address: "" };
    } else if (relay?.commands.includes(command)) {
      this.said = undefined;
      this.does(command, relay);
    }
  }

  /** The command `command`, which applies to `on`: its form opens, or it is asked for at once. */
  private does(command: RelayCommand, { relay, name, address }: Listed): void {
    const at = AT_ONCE[command];
    if (at) {
      this.asks(at, { relay }, undefined);
    } else if (command === "pair_again") {
      this.form = { kind: "pair", relay, address };
    } else if (command === "edit") {
      this.form = { kind: "edit", relay, name, address };
    } else {
      this.form = { kind: "forget", relay, name };
    }
  }

  /** The key of the command `command` was pressed: Pair pairs again with the highlighted relay where that applies, as in the terminal monitor. */
  keyed(command: RelayCommand): void {
    const again = command === "pair" && this.relay?.commands.includes("pair_again");
    this.runs(again ? "pair_again" : command);
  }

  /**
   * The user submits the pairing form with `address` and `pin` as typed.
   * Whether the web monitor was asked. The PIN goes to the request and is
   * kept nowhere.
   */
  submits(address: string, pin: string): boolean {
    const form = this.pairable;
    if (!form) {
      return false;
    }
    const to = form.relay === null ? address.trim() : form.address;
    const typed = digits(pin);
    this.error = unfit(to, typed);
    if (this.error === undefined) {
      const named = form.relay === null ? { relay: null, address: to } : { relay: form.relay, address: null };
      this.pairing = this.send("relay_pair", { ...named, pin: typed as string });
      form.address = to;
    }
    return this.pairs;
  }

  /** The open pairing form, while no pairing of this web view runs. */
  private get pairable(): (Form & { kind: "pair" }) | undefined {
    const { form } = this;
    return form?.kind === "pair" && !this.pairs ? form : undefined;
  }

  /** The user saves the open form with `name` and `address` as typed. Only what changed is asked for, and nothing where nothing did. */
  saves(name: string, address: string): void {
    const { form } = this;
    if (form?.kind === "naming") {
      this.edits(form, long(name), changed(name.trim(), form.name), null);
    } else if (form?.kind === "edit") {
      this.edits(form, long(name, address), changed(name, form.name), changed(address, form.address));
    }
  }

  /** Asks for the new `name` and `address` of the relay of `form`, unless what was typed is too long, which `error` then says. */
  private edits(form: Form, error: string | undefined, name: string | null, address: string | null): void {
    this.error = error;
    if (name === null && address === null) {
      this.form = undefined;
    } else if (this.error === undefined) {
      this.asks("relay_edit", { relay: form.relay, name, address }, form);
    }
  }

  /** The user confirmed that the relay of the open confirmation is forgotten. That is asked for once. */
  forgets(): void {
    const { form } = this;
    if (form?.kind === "forget") {
      this.form = undefined;
      this.asks("relay_forget", { relay: form.relay }, undefined);
    }
  }

  private asks(type: string, fields: Record<string, string | null>, form: Form | undefined): void {
    this.waiting.set(this.send(type, fields), form);
  }

  /** The open form is closed with nothing asked. A pairing that was submitted goes on. */
  cancels(): void {
    this.form = undefined;
    this.error = undefined;
  }

  /** The connection is lost: what was not answered never will be. */
  lost(): void {
    this.waiting.clear();
    if (this.pairs) {
      this.pairing = undefined;
      this.tells(UNHEARD, this.form?.kind === "pair" ? this.form : undefined);
    }
  }

  /** The web monitor answered a request. Whether it was one of the dialog's. */
  answered(result: Result): boolean {
    if (result.id === this.pairing) {
      this.pairing = undefined;
      this.paired(result);
      return true;
    }
    const mine = this.waiting.has(result.id);
    if (mine) {
      this.ended(result, this.waiting.get(result.id));
      this.waiting.delete(result.id);
    }
    return mine;
  }

  /** A request of `form`, or of none, ended as `result`: a refusal is said, and a form that waited for it closes. */
  private ended(result: Result, form: Form | undefined): void {
    if (result.error) {
      this.tells(refusal(result.error), form);
    } else if (form === this.form) {
      this.cancels();
    }
  }

  /** The pairing ended as `result`: a new relay is named next, and a refusal leaves the form as it is. */
  private paired(result: Result): void {
    const pairing = this.form?.kind === "pair" ? this.form : undefined;
    if (result.error) {
      this.tells(refusal(result.error), pairing);
      return;
    }
    this.highlighted = (result as Linked).relay;
    this.error = undefined;
    if (pairing) {
      // Its own form gives way. Another form that is open stays.
      this.form = undefined;
    }
    this.names(result as Linked);
  }

  /** The relay of `linked` was paired with: one that was known says so, and a new one is named, unless another form is open. */
  private names({ relay, name, suggested, fingerprint, known }: Linked): void {
    if (known) {
      this.said = `paired with ${undirected(name)} (key fingerprint ${undirected(fingerprint)})`;
    } else if (!this.form) {
      this.form = { kind: "naming", relay, name, suggested, fingerprint };
    }
  }

  /** Says `text` in `form` if that is open still, and else under the list. */
  private tells(text: string, form: Form | undefined): void {
    if (form !== undefined && form === this.form) {
      this.error = text;
    } else {
      this.said = text;
    }
  }
}

/** What a refused request says: the web monitor's words, or those of its code. */
function refusal(error: NonNullable<Result["error"]>): string {
  return error.text ?? REFUSED[error.code] ?? "The web monitor could not do that";
}
