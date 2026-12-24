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
import { unbase64url } from "./bytes";
import { type Socket, VIOLATION, type Wire } from "./connection";
import { type Credential, signIn } from "./credential";

/** The close code of a socket whose page is of another build. */
export const OUT_OF_DATE = 4000;

/** The close code of a socket whose browser is not paired. */
export const NOT_PAIRED = 4003;

/** What becomes of a socket that is to sign in. */
export type Outcome = {
  /**
   * The page has answered the challenge. `wire` is the socket for what
   * comes after: it hears and closes as the socket does.
   */
  answered(wire: Wire): void;
  /** The browser is not paired. It can be said after `answered`. */
  refused(): void;
  /** The page is of another build than the web monitor. */
  outOfDate(): void;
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
function closed(code: number, outcome: Outcome): void {
  if (code === NOT_PAIRED) {
    outcome.refused();
  } else if (code === OUT_OF_DATE) {
    outcome.outOfDate();
  }
}

/**
 * Answers the challenge that comes first on `socket` with
 * `respond(nonce)`, a `sign_in` message, and tells `outcome` what became of
 * it. A first message that is no challenge closes the socket.
 */
export function answer(
  socket: Socket,
  respond: (nonce: Uint8Array) => Promise<string>,
  outcome: Outcome,
): void {
  const wire: Wire = {
    send: (data) => socket.send(data),
    close: (code) => socket.close(code),
    onmessage: null,
    onclose: null,
  };
  socket.binaryType = "arraybuffer";
  socket.onclose = (event) => {
    socket.onmessage = null;
    socket.onclose = null;
    wire.onclose?.call(socket as WebSocket, event);
    closed(event.code, outcome);
  };
  socket.onmessage = async ({ data }) => {
    socket.onmessage = (event) => wire.onmessage?.call(socket as WebSocket, event);
    let challenge: Uint8Array;
    try {
      challenge = nonce(data);
    } catch {
      socket.close(VIOLATION);
      return;
    }
    socket.send(await respond(challenge));
    outcome.answered(wire);
  };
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
  /** Shows the web view, which `wire` tells of the user's sessions. */
  view(wire: Wire): void;
  /** The web monitor is of the page's build. */
  match(): void;
  /** The web monitor is of another build. */
  differ(): void;
};

/** Signs in with `credential` on a new socket, and shows what comes of it. */
export function enter(page: Page, credential: Credential): void {
  answer(page.connect(), (nonce) => signIn(credential, nonce, page.address), {
    answered(wire) {
      // Only a page of the web monitor's build is sent a challenge.
      page.match();
      page.view(wire);
    },
    refused: () => page.pair(true),
    outOfDate: () => page.differ(),
  });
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
