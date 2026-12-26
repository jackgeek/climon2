// Draws the composer, a panel over the session, and hears its field and its
// buttons (resolutions #241 and #1139, item 29; WUI-11 and WLOSS-04 of the
// web monitor acceptance documents). What it holds and what is inserted is
// composer.ts's, which outlives this panel. Cancel is a button that closes
// it, as every other way to close a panel is (sheet.ts): the text stays.
//
// The document holds the text only while the composer is open.
import { type Composer, waiting } from "./composer";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The buttons that go through the earlier inserts, and how many steps back each goes. */
const WAYS = [
  ["compose-back", 1],
  ["compose-forward", -1],
] as const;

/** What the composer needs of the page. */
export type Around = {
  composer: Composer;
  /** Whether the web view is connected and has the session: what is inserted now goes to it. */
  drives(): boolean;
  /** Whether `text` can be inserted now. When not, the user is told why. */
  takes(text: string): boolean;
  /** Pastes `text` into the session, which no panel covers any more. */
  inserts(text: string): void;
};

export class ComposePanel {
  private readonly field = element("compose-text") as HTMLTextAreaElement;

  /** `close` closes this panel, which is on top. */
  constructor(
    private readonly around: Around,
    close: () => void,
    signal: AbortSignal,
  ) {
    const { composer } = around;
    this.field.addEventListener("input", () => composer.writes(this.field.value), { signal });
    for (const [id, by] of WAYS) {
      element(id).addEventListener(
        "click",
        () => {
          composer.moves(by);
          this.shows();
        },
        { signal },
      );
    }
    element("compose-cancel").addEventListener("click", close, { signal });
    element("compose-insert").addEventListener(
      "click",
      () => {
        const text = composer.inserts((text) => around.takes(text));
        if (text !== undefined) {
          // First: a session that is covered takes no paste.
          close();
          around.inserts(text);
        }
      },
      { signal },
    );
  }

  /**
   * Shows the composer over `session`, or nothing of it where it is not
   * `open`. While the connection is `lost`, or the session is not this web
   * view's to type into, the text can be changed and not inserted.
   */
  draw(open: boolean, session: string | null, lost: boolean): void {
    this.around.composer.shows(session);
    if (open) {
      this.shows();
      this.arms(lost);
    } else {
      this.field.value = "";
    }
  }

  /** Shows the text that is in the field, and which ways lead to another. */
  private shows(): void {
    const { composer } = this.around;
    // Written anew, the same text would lose the place of the cursor.
    if (this.field.value !== composer.text) {
      this.field.value = composer.text;
    }
    for (const [id, by] of WAYS) {
      // One that was disabled would lose the keyboard as it is pressed.
      element(id).setAttribute("aria-disabled", `${!composer.leads(by)}`);
    }
  }

  /** Lets the user insert or not, and says why not. */
  private arms(lost: boolean): void {
    const says = waiting({ lost, drives: this.around.drives() });
    const insert = element("compose-insert") as HTMLButtonElement;
    if (says && document.activeElement === insert) {
      // A button that is disabled does not keep the keyboard.
      element("compose-cancel").focus();
    }
    insert.disabled = says !== "";
    // A screen reader is told when it changes, and not when it is told again.
    if (element("compose-waits").textContent !== says) {
      element("compose-waits").textContent = says;
    }
  }
}
