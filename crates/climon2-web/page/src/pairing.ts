// How a new browser pairs with a code (web view protocol, Pairing with a
// code): it makes a key, enters the code with it, shows the key's check
// number while it waits, and asks every two seconds what became of its
// pairing. Only the approval where the pairing was started admits it. The
// key is kept only once the browser is paired.
import { base64url } from "./bytes";
import { type Credential, checkNumber } from "./credential";
import { named } from "./paired";

/** How long the browser waits before it asks after its pairing again, in ms. */
export const ASK_EVERY = 2_000;

/**
 * Why the browser is not paired: the code was `refused`, the pairing went
 * `unanswered` for five minutes or `ended` otherwise, the web monitor
 * `failed` to answer, the browser left its key `unkept`, or its pairing was
 * `revoked` or ran out. Or the user had the browser forget its key: it is
 * `forgotten`, or the browser left it `undeleted`.
 */
export type Said =
  | "refused"
  | "unanswered"
  | "ended"
  | "failed"
  | "unkept"
  | "revoked"
  | "forgotten"
  | "undeleted";

/** What the pairing page shows. */
export type State =
  /** The boxes for a code, and what came of the last one. */
  | { at: "entering"; said: Said | null }
  /** A code is on its way. */
  | { at: "sending" }
  /**
   * The check number, such as `041 977`, while the browser waits for
   * approval. `by` is the name of the paired browser that started the
   * pairing, where one did: the approval is waited for there.
   */
  | { at: "waiting"; check: string; by: string | null };

/** What a browser is to a pairing. */
export type Browser = {
  /** A new credential. */
  make(): Promise<Credential>;
  /** Keeps `credential` in place of any that the browser kept. */
  keep(credential: Credential): Promise<void>;
  /**
   * Sends `body` to `path` of the web monitor. It gives the answer's
   * object, which is empty for an answer that has none, and fails when no
   * answer came. It gives null when the page is out of date: the page then
   * reloads or stops, and the pairing does nothing more.
   */
  post(
    path: string,
    body: Record<string, string>,
  ): Promise<{ result?: unknown; started_by?: unknown } | null>;
  /** What the browser calls itself. */
  name: string;
  show(state: State): void;
  /** The browser is paired, and `credential` is kept. */
  paired(credential: Credential): void;
};

/**
 * The name of the paired browser that started the pairing, as the web
 * monitor's answer gives it in `started_by`: text from another browser,
 * cleaned as every name is. Null where the answer names none.
 */
function starter(started_by: unknown): string | null {
  return (typeof started_by === "string" && named(started_by)) || null;
}

/** One showing of the pairing page, from the boxes to a paired browser. */
export class Pairing {
  /** Whether a code can be entered: none is on its way or waits for approval. */
  private entering = true;
  /** The key of this pairing, from its first code until the pairing is over. */
  private credential: Credential | undefined;

  constructor(private readonly browser: Browser) {}

  /** Enters `code`, as the user typed it. */
  async enter(code: string): Promise<void> {
    if (!this.entering) {
      return;
    }
    this.entering = false;
    this.browser.show({ at: "sending" });
    const said = await this.sent(code).catch(() => "failed" as const);
    if (said) {
      this.back(said);
    }
  }

  /** Sends `code`, and says why the boxes are to be shown again, when they are. */
  private async sent(code: string): Promise<Said | null> {
    this.credential ??= await this.browser.make();
    const credential = this.credential;
    const key = base64url(credential.publicKey);
    const answer = await this.browser.post("/pair", { code, key, name: this.browser.name });
    if (answer === null) {
      return null;
    }
    if (answer.result !== "waiting") {
      return "refused";
    }
    const check = await checkNumber(credential.publicKey);
    this.browser.show({ at: "waiting", check, by: starter(answer.started_by) });
    this.later(credential, key);
    return null;
  }

  private later(credential: Credential, key: string): void {
    setTimeout(() => this.ask(credential, key), ASK_EVERY);
  }

  /** Asks what became of the pairing. A question that gets no answer is asked again. */
  private async ask(credential: Credential, key: string): Promise<void> {
    const answer = await this.browser
      .post("/pair/status", { key })
      .catch(() => ({ result: "waiting" }));
    if (answer === null) {
      return;
    }
    const { result } = answer;
    if (result === "waiting") {
      this.later(credential, key);
    } else if (result === "paired") {
      await this.browser.keep(credential).then(
        () => this.browser.paired(credential),
        () => this.back("unkept"),
      );
    } else {
      this.back(result === "unanswered" ? "unanswered" : "ended");
    }
  }

  /**
   * Shows the boxes again, and why. A pairing that is over takes its key
   * with it. An answer that was lost may yet be the one that took the code,
   * so the key stays for the next try.
   */
  private back(said: Said): void {
    if (said !== "failed") {
      this.credential = undefined;
    }
    this.entering = true;
    this.browser.show({ at: "entering", said });
  }
}
