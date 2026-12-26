// How the page signs in on a socket (web view protocol, Signing in): the
// web monitor's first message is a challenge, the page answers it with a
// signature of its credential, and the socket is a web view's from then on.
// The web monitor says nothing when the answer is good. A browser that is
// not paired, or is paired no longer, has its socket closed with one code,
// and a page of another build with another, before any challenge. A
// browser whose pairing was revoked while it was connected has its socket
// closed with that same code. Either way the page then holds nothing but
// the pairing page, and the key stays where the browser kept it: a refusal
// never removes it.
//
// Each connection is one attempt (attempts.ts), on a socket and a challenge
// of its own. It is over once: when its socket closes, when the page closes
// it, or when it is abandoned. From then on nothing is heard from its socket
// and nothing is sent on it, whatever was still under way.
import type { Attempt, Progress } from "./attempts";
import { type Bytes, unbase64url } from "./bytes";
import type { Live, Wire } from "./connection";
import { type Credential, signIn } from "./credential";
import { VIOLATION } from "./loss";

/** The close code of a socket whose page is of another build. */
export const OUT_OF_DATE = 4000;

/** The close code of a socket whose browser is not paired. */
export const NOT_PAIRED = 4003;

/** A WebSocket of the page's: its terminal bytes come as a buffer, once it says so. */
export type Socket = Pick<WebSocket, "binaryType" | "send" | "close" | "onopen" | "onmessage" | "onclose">;

/** What becomes of a socket that is to sign in. It is one of the last three once, and nothing after it. */
export type Outcome = {
  /** The web monitor accepted the socket. */
  opened(): void;
  /**
   * The page has answered the challenge. `wire` is the socket for what
   * comes after, whose end `wire` says first.
   */
  answered(wire: Wire): void;
  /** The web monitor sent something after the answer, so it was good. It is said before `wire` hears of it. */
  accepted(): void;
  /** The browser is not paired. */
  refused(): void;
  /** The page is of another build than the web monitor. */
  outOfDate(): void;
  /** It is over in another way, with `code` if with any. */
  ended(code?: number): void;
};

/** The nonce of the challenge that `data` holds. It throws when `data` holds none. */
function nonce(data: string): Uint8Array {
  const message = JSON.parse(data);
  if (message.type !== "challenge") {
    throw new TypeError();
  }
  return unbase64url(message.nonce);
}

/** Tells `outcome` what `code`, which closed the socket, says of the page. */
function closed(code: number | undefined, outcome: Outcome): void {
  if (code === NOT_PAIRED) {
    outcome.refused();
  } else if (code === OUT_OF_DATE) {
    outcome.outOfDate();
  } else {
    outcome.ended(code);
  }
}

/** A socket on its way from its challenge to its end. It is the web view's `Wire` once the page has signed in on it. */
class Signing implements Wire {
  onmessage: Wire["onmessage"] = null;
  onclose: Wire["onclose"] = null;
  private over = false;

  constructor(
    private readonly socket: Socket,
    private readonly respond: (nonce: Uint8Array) => Promise<string>,
    private readonly outcome: Outcome,
  ) {
    socket.binaryType = "arraybuffer";
    socket.onopen = () => outcome.opened();
    socket.onclose = ({ code }) => {
      this.leaves();
      this.onclose?.({ code });
      closed(code, outcome);
    };
    socket.onmessage = ({ data }) => {
      socket.onmessage = null;
      void this.challenged(data);
    };
  }

  send(data: string | Bytes): void {
    this.socket.send(data);
  }

  close(code?: number): void {
    this.leaves();
    this.socket.close(code);
    this.outcome.ended(code);
  }

  /** Ends it, and `outcome` is told nothing from then on. */
  abandon(): void {
    if (!this.over) {
      this.leaves();
      this.socket.close();
      this.onclose?.({});
    }
  }

  /** Nothing of the socket is heard any more. */
  private leaves(): void {
    const { socket } = this;
    this.over = true;
    socket.onopen = null;
    socket.onmessage = null;
    socket.onclose = null;
  }

  /** Answers the challenge in `data`. The socket may be over by the time that it is signed. */
  private async challenged(data: string): Promise<void> {
    let challenge: Uint8Array;
    try {
      challenge = nonce(data);
    } catch {
      this.close(VIOLATION);
      return;
    }
    const signed = await this.respond(challenge);
    if (!this.over) {
      this.signed(signed);
    }
  }

  /** Sends `message`, the answer to the challenge. What comes after it is the web view's. */
  private signed(message: string): void {
    const { socket, outcome } = this;
    const hears = (event: MessageEvent) => this.onmessage?.(event);
    socket.send(message);
    socket.onmessage = (event) => {
      socket.onmessage = hears;
      outcome.accepted();
      hears(event);
    };
    outcome.answered(this);
  }
}

/**
 * Answers the challenge that comes first on `socket` with
 * `respond(nonce)`, a `sign_in` message, and tells `outcome` what became of
 * it. A first message that is no challenge closes the socket. Returns what
 * abandons it: `outcome` is told nothing from then on.
 */
export function answer(
  socket: Socket,
  respond: (nonce: Uint8Array) => Promise<string>,
  outcome: Outcome,
): () => void {
  const signing = new Signing(socket, respond, outcome);
  return () => signing.abandon();
}

/** What the page is to the code that signs it in. */
export type Page = {
  /** The key pair the browser kept, if it kept one. */
  kept(): Promise<Credential | undefined>;
  /** A new socket to the web monitor. */
  connect(): Socket;
  /** The address the page was loaded from, as the browser states it. */
  address: string;
  /**
   * Shows the pairing page and nothing else. `refused` says that the web
   * monitor refused the key that the browser kept, and the page says so.
   */
  pair(refused: boolean): void;
  /**
   * Shows the web view, which `wire` tells of the user's sessions. `asked`
   * says that the user had the page connect, and not the page itself.
   */
  view(wire: Wire, asked: boolean): Live;
  /** Has the page connected by `attempt` from now on. */
  connects(attempt: Attempt): void;
  /** The web monitor is of the page's build. */
  match(): void;
  /** The web monitor is of another build. */
  differ(): void;
};

/** One attempt to sign in with `credential` on a new socket, which shows what comes of it. The user `asked` for it, or the page makes it by itself. */
function attempt(page: Page, credential: Credential, progress: Progress, asked: boolean): () => void {
  let live: Live;
  return answer(page.connect(), (nonce) => signIn(credential, nonce, page.address), {
    opened: progress.opened,
    answered(wire) {
      // Only a page of the web monitor's build is sent a challenge.
      page.match();
      live = page.view(wire, asked);
    },
    accepted: () => progress.connected(live),
    refused() {
      progress.stopped();
      page.pair(true);
    },
    outOfDate() {
      progress.stopped();
      page.differ();
    },
    ended: progress.ended,
  });
}

/** Has the page signed in with `credential`, now and whenever its connection is lost. */
export function enter(page: Page, credential: Credential): void {
  page.connects((progress, asked) => attempt(page, credential, progress, asked));
}

/**
 * Opens the page: a browser that kept a key signs in with it, and one that
 * kept none, or cannot say, is shown the pairing page.
 */
export async function start(page: Page): Promise<void> {
  const credential = await page.kept().catch(() => undefined);
  if (credential) {
    enter(page, credential);
  } else {
    page.pair(false);
  }
}
