// The page's end of a connection that has signed in (web view protocol,
// Opening and liveness): it says `hello`, answers each `ping`, and counts
// the web monitor lost when nothing comes from it for 15 seconds. Asked for a
// sign of life, it sends a `ping` of its own and gives the web monitor 3
// seconds for the `pong`. Signing in is what comes before this (signin.ts),
// and connecting again what comes after (attempts.ts).
import type { Bytes } from "./bytes";
import type { Message } from "./messages";

/** How long the web monitor may send nothing before it counts as lost, in ms. */
export const SILENCE = 15_000;

/** How long the web monitor may take to answer the page's own `ping`, in ms. */
export const ANSWER = 3_000;

/** The close code for a message the protocol does not allow. */
export const VIOLATION = 4007;

const PING = JSON.stringify({ type: "ping" });
const PONG = JSON.stringify({ type: "pong" });

/** A socket on which the page has signed in. It says nothing more once it is over. */
export type Wire = {
  send(data: string | Bytes): void;
  /** Ends it, with `code` if with any. Its end is not said to `onclose`. */
  close(code?: number): void;
  onmessage: ((event: Pick<MessageEvent, "data">) => void) | null;
  /** It is over, with a close code if it has one. */
  onclose: ((event: { code?: number }) => void) | null;
};

/** What the page may ask of a connection that has begun. */
export type Live = {
  /** Asks for a sign of life, and ends the connection if there is none. */
  checks(): void;
};

/** What becomes of a connection. */
export type Hearer = {
  /** Something came: any message, a `ping` and terminal bytes too. It is said before what came is acted on. */
  heard(): void;
  /** For how long nothing came, in ms of the page's clock, which goes on while the page sleeps. */
  quiet(): number;
  /** A message with news came. */
  told(message: Exclude<Message, { type: "ping" | "pong" }>): void;
  /** Terminal bytes came. Gives whether they may come now. */
  bytes(data: Uint8Array): boolean;
  /**
   * The connection is over. It is said once, and nothing is told after it.
   * `code` is the close code of a socket that the other side closed, which
   * the browser makes up where none was sent.
   */
  lost(code?: number): void;
};

/** The types of the messages that the page knows. */
const KNOWN = [
  "setup",
  "monitor",
  "sessions",
  "relays",
  "selection",
  "show",
  "result",
  "part_ack",
  "input_discarded",
  "preferences",
  "browsers",
  "pairing",
  "notice",
  "toast",
  "ping",
  "pong",
];

/** The message `data` holds, or null when it is none that the page knows. */
function read(data: string): Message | null {
  try {
    const message = JSON.parse(data);
    return KNOWN.includes(message.type) ? message : null;
  } catch {
    return null;
  }
}

/** Acts on `message`: answers a `ping`, says when a `pong` `answered` the page's own, and gives `hearer` what is news. */
function take(message: Message, wire: Wire, hearer: Hearer, answered: () => void): void {
  if (message.type === "ping") {
    wire.send(PONG);
  } else if (message.type === "pong") {
    answered();
  } else {
    hearer.told(message);
  }
}

/**
 * Takes what one message of `wire` holds: terminal bytes, or a text message.
 * False when the protocol does not allow it.
 */
function taken(
  data: string | ArrayBuffer,
  wire: Wire,
  hearer: Hearer,
  answered: () => void,
): boolean {
  if (typeof data !== "string") {
    return hearer.bytes(new Uint8Array(data));
  }
  const message = read(data);
  if (message !== null) {
    take(message, wire, hearer, answered);
  }
  return message !== null;
}

/**
 * Says `hello` on `wire`, a socket on which the page has just signed in, and
 * gives `hearer` what comes until the connection is over.
 */
export function begin(wire: Wire, hello: string, hearer: Hearer): Live {
  let asked: ReturnType<typeof setTimeout> | undefined;
  /** No `pong` is waited for any more. */
  const answered = () => {
    clearTimeout(asked);
    asked = undefined;
  };
  const over = (code?: number) => {
    clearTimeout(silence);
    answered();
    wire.onmessage = null;
    wire.onclose = null;
    hearer.lost(code);
  };
  /** Ends the connection. Its close may take long, and is not waited for. */
  const end = (code?: number) => {
    over();
    wire.close(code);
  };
  let silence = setTimeout(end, SILENCE);
  wire.onclose = ({ code }) => over(code);
  wire.onmessage = ({ data }) => {
    clearTimeout(silence);
    silence = setTimeout(end, SILENCE);
    hearer.heard();
    if (!taken(data, wire, hearer, answered)) {
      end(VIOLATION);
    }
  };
  wire.send(hello);
  return {
    checks() {
      if (hearer.quiet() >= SILENCE) {
        end();
      } else if (asked === undefined) {
        wire.send(PING);
        asked = setTimeout(end, ANSWER);
      }
    },
  };
}
