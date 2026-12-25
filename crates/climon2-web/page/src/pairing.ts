// How a new browser pairs with a code (web view protocol, Pairing with a
// code): it makes a key, enters the code with it, shows the key's check
// number while it waits, and asks every two seconds what became of its
// pairing. Only the approval where the pairing was started admits it. The
// key is kept only once the browser is paired.
//
// A browser that lost its key pairs again with a passkey, where its user
// added one (web view protocol, Pairing with a passkey): it makes a key,
// asks for a challenge for it, has the user's device use a passkey for
// that challenge, and sends on what the device returned. No code is
// entered, no check number is shown and nobody approves it: the web
// monitor takes the passkey for its user, or refuses it without a reason.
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
 * `forgotten`, or the browser left it `undeleted`. Of a passkey: the device
 * gave none, so it went `unused`, the web monitor left it `unaccepted`, or
 * it is `full` of paired browsers.
 */
export type Said =
  | "refused"
  | "unanswered"
  | "ended"
  | "failed"
  | "unkept"
  | "revoked"
  | "forgotten"
  | "undeleted"
  | "unused"
  | "unaccepted"
  | "full";

/** What the pairing page shows. */
export type State =
  /** The boxes for a code, and what came of the last one. */
  | { at: "entering"; said: Said | null }
  /** A code is on its way. */
  | { at: "sending" }
  /** The user's device is asked for a passkey, or what it returned is on its way. */
  | { at: "asking" }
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
  ): Promise<{ result?: unknown; started_by?: unknown; challenge?: unknown } | null>;
  /**
   * Has the user's device use a passkey of this address for `challenge`.
   * It gives what the device returned, as the fields of `POST /passkey`,
   * and nothing, or a failure, when no passkey was used.
   */
  use(challenge: string): Promise<Record<string, string> | undefined>;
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

  /** Pairs with a passkey, which the user's device is asked for. */
  async passkey(): Promise<void> {
    if (!this.entering) {
      return;
    }
    this.entering = false;
    this.browser.show({ at: "asking" });
    const said = await this.used().catch(() => "failed" as const);
    if (said) {
      this.back(said);
    }
  }

  /** Has a passkey used for a new challenge, and says why the boxes are to be shown again, when they are. */
  private async used(): Promise<Said | null> {
    this.credential ??= await this.browser.make();
    const credential = this.credential;
    const key = base64url(credential.publicKey);
    const given = await this.challenged(key);
    if (given === null || typeof given === "string") {
      return given;
    }
    const fields = await this.browser.use(given.challenge).catch(() => undefined);
    return fields ? this.returned(credential, { key, name: this.browser.name, ...fields }) : "unused";
  }

  /** Asks for the challenge of a pairing of `key` with a passkey, and gives it, or why there is none. */
  private async challenged(key: string): Promise<{ challenge: string } | Said | null> {
    const given = await this.browser.post("/passkey/challenge", { key });
    if (given === null) {
      return null;
    }
    const { result, challenge } = given;
    return result === "challenge" && typeof challenge === "string" ? { challenge } : "failed";
  }

  /** Sends on what the device returned, in `body`, for `credential`, which is paired by it or not. */
  private async returned(credential: Credential, body: Record<string, string>): Promise<Said | null> {
    const answer = await this.browser.post("/passkey", body);
    if (answer === null) {
      return null;
    }
    if (answer.result === "paired") {
      await this.kept(credential);
      return null;
    }
    return answer.result === "full" ? "full" : "unaccepted";
  }

  /** The web monitor paired `credential`: the browser keeps it and is paired, or says that it kept none. */
  private kept(credential: Credential): Promise<void> {
    return this.browser.keep(credential).then(
      () => this.browser.paired(credential),
      () => this.back("unkept"),
    );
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
      await this.kept(credential);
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
