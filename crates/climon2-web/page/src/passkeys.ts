// The passkeys in Settings (WSIGN-10, WREV-05; resolution #236, item 10;
// web view protocol, Adding a passkey): what the list says of each, and
// how one is added and removed. The list is the web monitor's, told whole
// with the paired browsers at every change.
//
// A passkey is added in three steps. The web monitor is asked for a
// challenge (`passkey_begin`). The browser has the user's device make a
// passkey for it, and the device verifies its user. What the browser
// returned is handed over under the name the user gave (`passkey_add`),
// and the web monitor keeps it or refuses it. A challenge is its
// connection's alone, so a lost connection ends an adding at any step. The
// page keeps nothing of a passkey: the challenge goes to the browser and
// what the browser returned to the web monitor, and neither is held after.
//
// A name is text that a browser supplied: it is cleaned as a paired
// browser's is, and only ever shown as text.
import type { Passkey, Result } from "./messages";
import { named, when } from "./paired";
import { type Begun, creation, made } from "./passkey";
import { undirected } from "./supplied";

/** What the list says of one passkey. */
export type Line = {
  /** Its passkey ID, by which it is removed. */
  id: string;
  name: string;
  /** When it was added. */
  added: string;
};

/** The lines of `passkeys`, in their order. */
export function lines(passkeys: readonly Passkey[]): Line[] {
  return passkeys.map(({ id, name, added }) => ({ id, name: named(name), added: when(added) }));
}

/** One line for `count` passkeys: how many there are, or what one is for. */
export function summary(count: number): string {
  if (count === 0) {
    return "No passkeys. A passkey lets a browser that lost its pairing pair again without a code.";
  }
  return `${count} passkey${count === 1 ? "" : "s"}`;
}

/** What the page says when no passkey could be asked for or handed over. */
const UNABLE = "This browser could not have a passkey made here.";

/** What the page says when a device made no passkey, by the name of the browser's error. */
const UNMADE = new Map([
  ["InvalidStateError", "That device holds a passkey of this web monitor already."],
  ["NotAllowedError", "No passkey was added: the device made none, or the browser did not allow it."],
]);

/** What the page says of a passkey that a device made and the web monitor was not told of. */
const UNKNOWN =
  "A passkey was made as the connection was lost, and the web monitor does not know it. Remove it from your device.";

/** What the page says of a refusal by its code. Any other is told in the web monitor's words. */
const REFUSED = new Map([
  ["full", "32 passkeys are kept already. Remove one before you add another."],
  ["invalid", "The web monitor did not take that passkey."],
  ["gone", "That passkey is no longer listed."],
]);

/** What the page says of a refusal that came with no words. */
const FAILED = "The web monitor could not do that.";

/** What follows the refusal of a passkey that a device has made. */
const KEPT = " If your device kept it, remove it there.";

/** What the page says of `error`, with which a request was refused. */
function refusal(error: NonNullable<Result["error"]>): string {
  return REFUSED.get(error.code) ?? error.text ?? FAILED;
}

/** What the page says of `error`, with which the browser answered when it was asked for a new passkey. */
function unmade(error: unknown): string {
  return UNMADE.get(String((error as Error | undefined)?.name)) ?? UNABLE;
}

/** What the passkeys ask of the rest of the page. */
export type Around = {
  /** The host name of the address the page was loaded from: a passkey is made for it. */
  host: string;
  /** Sends the request `type` with `fields`, and gives its number. */
  make(type: string, fields: object): number;
  /**
   * Has the browser ask a device for a new passkey. It gives what the
   * browser returned, and fails when no passkey was made. `signal`
   * abandons it.
   */
  create(options: PublicKeyCredentialCreationOptions, signal: AbortSignal): Promise<unknown>;
  /** Tells the user `text`. */
  say(text: string): void;
  /** Whether a passkey is being added has changed. */
  changed(): void;
  /** The passkey was added: the name that was typed for it is used up. */
  added(): void;
};

/**
 * How far the adding of the passkey `name` is. It waits for the answer to
 * the request `id`: to the one that began it, or, once `handed`, to the one
 * that handed the passkey over. Between the two it has no request, and
 * waits for the device, which `abandon` ends.
 */
type Step = { name: string; id?: number; handed?: true; abandon?: AbortController };

export class Passkeys {
  /** The adding that is under way, if one is. */
  private step: Step | undefined;
  /** The name of each passkey whose removal waits for its answer, by the request's number. */
  private readonly removing = new Map<number, string>();

  constructor(private readonly around: Around) {}

  /** Whether a passkey is being added: no other is begun meanwhile. */
  get adding(): boolean {
    return this.step !== undefined;
  }

  /** The user adds a passkey that they call `text`. */
  add(text: string): void {
    const name = named(text);
    if (this.adding || name === "") {
      return;
    }
    this.step = { name, id: this.around.make("passkey_begin", {}) };
    this.around.changed();
  }

  /** The user removes the passkey of `line`. Nothing is asked first. */
  remove({ id, name }: Pick<Line, "id" | "name">): void {
    this.removing.set(this.around.make("passkey_revoke", { passkey: id }), name);
  }

  /** The web monitor answered a request with `result`, which may be one of these. */
  answered(result: Result): void {
    const removed = this.removing.get(result.id);
    if (removed === undefined) {
      this.waited(result);
      return;
    }
    this.removing.delete(result.id);
    this.around.say(result.error ? refusal(result.error) : `The passkey ${undirected(removed)} was removed.`);
  }

  /** Moves the adding on, if `result` answers the request that it waits for. */
  private waited(result: Result): void {
    const { step } = this;
    if (step?.id === result.id) {
      this.moves(step, result);
    }
  }

  /** The connection is lost: what was under way on it is over, and its device is asked no longer. */
  loses(): void {
    this.step?.abandon?.abort();
    this.step = undefined;
    this.removing.clear();
    this.around.changed();
  }

  /** `result` answers the request that the adding at `step` waits for. */
  private moves({ handed, name }: Step, result: Result): void {
    const { error } = result;
    if (handed) {
      this.handed(name, error);
    } else if ("challenge" in result) {
      void this.makes(name, result as Result & Begun);
    } else {
      this.ends(error ? refusal(error) : FAILED);
    }
  }

  /** Has a device make the passkey `name` for what the web monitor gave in `begun`, and hands it over. */
  private makes(name: string, begun: Begun): Promise<void> {
    const abandon = new AbortController();
    const mine: Step = { name, abandon };
    this.step = mine;
    const { around } = this;
    // The browser is asked at once. A challenge that is not as the protocol
    // writes it fails as a device does that made nothing.
    const asked = new Promise((resolve) => {
      resolve(around.create(creation(begun, name, around.host), abandon.signal));
    });
    return asked.then(
      (returned) => this.hands(mine, name, made(returned)),
      (error) => {
        if (this.step === mine) {
          this.ends(unmade(error));
        }
      },
    );
  }

  /**
   * The device of the adding `mine` returned `fields` of the passkey
   * `name`, or what holds none. They are handed over on the connection
   * that gave their challenge, and on no other.
   */
  private hands(mine: Step, name: string, fields: ReturnType<typeof made>): void {
    const { around } = this;
    if (this.step === mine && fields) {
      this.step = { name, id: around.make("passkey_add", { name, ...fields }), handed: true };
    } else if (this.step === mine) {
      this.ends(UNABLE);
    } else if (fields) {
      around.say(UNKNOWN);
    }
  }

  /** The web monitor answered what was handed over of the passkey `name`: with `error`, or that it is added. */
  private handed(name: string, error: Result["error"]): void {
    if (error) {
      this.ends(refusal(error) + KEPT);
      return;
    }
    this.around.added();
    this.ends(`The passkey ${undirected(name)} was added.`);
  }

  /** The adding is over, and the user is told `text` of it. */
  private ends(text: string): void {
    this.step = undefined;
    this.around.say(text);
    this.around.changed();
  }
}
