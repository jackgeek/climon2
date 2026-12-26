// Draws the dialog of a pairing of another browser that this browser
// started (resolution #1139, item 9): the pairing code with the time it has
// left, then the check number of the browser that entered it, the address
// that browser used, a name for it, and Approve and Cancel. What it shows
// and which press of Approve counts is admitting.ts's. Whether it is open is
// the view's, which closes it as every panel closes; closing it cancels the
// pairing.
//
// The code and the check number are set as text, and are in the document
// only while the dialog shows them. A screen reader is told when a browser
// has entered the code, and its check number.
import { Admitting } from "./admitting";
import type { Invited } from "./messages";
import { NAME_MOST, named } from "./paired";
import { filled, plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** How often the time that a code has left is drawn again, in ms. */
const EVERY = 1000;

/** What the dialog asks of the rest of the page. */
export type Asks = {
  /** Sends the request `type` with `fields`. `done` is what the user is told once it is done. */
  ask(type: string, fields: object, done?: string): void;
};

export class PairDialog {
  private readonly heard = new AbortController();
  private readonly admitting = new Admitting(() => Date.now());
  private timer: ReturnType<typeof setInterval> | undefined;
  private lost = false;
  /** The check number of the browser whose suggested name the field was given. */
  private offered: string | undefined;

  constructor(asks: Asks) {
    const { signal } = this.heard;
    const panel = element("pair-panel");
    // Before the button that is pressed hears of it.
    for (const press of ["pointerdown", "keydown"]) {
      panel.addEventListener(press, () => this.admitting.pressed(), { capture: true, signal });
    }
    const name = element("pair-name") as HTMLInputElement;
    name.maxLength = NAME_MOST;
    element("pair-approve").addEventListener(
      "click",
      () => {
        if (this.admitting.approves() && !this.lost) {
          asks.ask("pairing_approve", { name: named(name.value) }, "The browser is paired.");
        }
      },
      { signal },
    );
  }

  /** The web monitor told how the pairing stands: `invited`, or null when none is under way. */
  tells(invited: Invited | null): void {
    this.admitting.tells(invited);
    this.draw();
  }

  /** The connection is `lost`, or there again. While it is lost the dialog shows the last that was told, and nothing is asked. */
  loses(lost: boolean): void {
    this.lost = lost;
    this.draw();
  }

  /** Shows nothing of a pairing any more, and hears nothing more. */
  close(): void {
    this.heard.abort();
    this.admitting.tells(null);
    this.lost = false;
    this.draw();
  }

  private draw(): void {
    const shown = this.admitting.shown;
    const [code, check] = [shown?.at === "code" ? shown : undefined, shown?.at === "check" ? shown : undefined];
    for (const [part, on] of [
      ["pair-entering", code],
      ["pair-checking", check],
    ] as const) {
      element(part).classList.toggle("off", !on);
      element(part).inert = !on;
    }
    plain(element("pair-address"), "pair", code?.address);
    element("pair-code").textContent = code?.code ?? "";
    element("pair-left").textContent = code?.left ?? "";
    // While the code shows, the room of the other state is that of the same
    // address, so that the dialog is as high then as later.
    plain(element("pair-from"), "pair", shown?.address);
    element("pair-number").textContent = check?.number ?? "";
    const name = element("pair-name") as HTMLInputElement;
    if (this.offered !== check?.number) {
      // Once for each browser: what the user types there stays.
      this.offered = check?.number;
      filled(name, "pair-field", check?.suggested);
    }
    const said = element("pair-said");
    // A screen reader is told when it changes, and not when it is told again.
    if (said.textContent !== this.admitting.said) {
      plain(said, "pair-said", this.admitting.said);
    }
    element("pair-lost").hidden = !this.lost;
    const disabled = [
      [name, !check || this.lost],
      [element("pair-approve"), !check || this.lost],
      [element("pair-cancel"), this.lost],
    ] as const;
    for (const [control, off] of disabled) {
      if (off && document.activeElement === control) {
        // A control that is disabled does not keep the keyboard.
        element("close-pair").focus();
      }
      (control as HTMLButtonElement | HTMLInputElement).disabled = off;
    }
    clearInterval(this.timer);
    this.timer = code ? setInterval(() => this.draw(), EVERY) : undefined;
  }
}
