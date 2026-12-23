// The page's end of a connection that has signed in (web view protocol,
// Opening and liveness): it says `hello`, answers each `ping`, and counts
// the web monitor lost when nothing comes from it for 15 seconds. Signing in
// is what comes before this, and connecting again what comes after.
import type { Message } from "./messages";

/** How long the web monitor may send nothing before it counts as lost, in ms. */
export const SILENCE = 15_000;

/** The close code for a message the protocol does not allow. */
export const VIOLATION = 4007;

const PONG = JSON.stringify({ type: "pong" });

/** What the page uses of a WebSocket. */
export type Wire = Pick<WebSocket, "send" | "close" | "onmessage" | "onclose">;

/** What becomes of a connection. */
export type Hearer = {
  /** A message with news came. */
  told(message: Exclude<Message, { type: "ping" | "pong" }>): void;
  /** The connection is over. It is said once, and nothing is told after it. */
  lost(): void;
};

/** The types of the messages that the page knows. */
const KNOWN = [
  "setup",
  "monitor",
  "sessions",
  "selection",
  "preferences",
  "browsers",
  "pairing",
  "notice",
  "ping",
  "pong",
];

/** The message `data` holds, or null when it is none that the page knows. */
function read(data: string): Message | null {
  try {
    // A binary message is no JSON either, once it is a string.
    const message = JSON.parse(data);
    return KNOWN.includes(message.type) ? message : null;
  } catch {
    return null;
  }
}

/** Acts on `message`: answers a `ping`, and gives `hearer` what is news. */
function take(message: Message, wire: Wire, hearer: Hearer): void {
  if (message.type === "ping") {
    wire.send(PONG);
  } else if (message.type !== "pong") {
    hearer.told(message);
  }
}

/**
 * Says `hello` on `wire`, a socket on which the page has just signed in, and
 * gives `hearer` what comes until the connection is over.
 */
export function begin(wire: Wire, hello: string, hearer: Hearer): void {
  const over = () => {
    clearTimeout(silence);
    wire.onmessage = null;
    wire.onclose = null;
    hearer.lost();
  };
  /** Ends the connection. Its close may take long, and is not waited for. */
  const end = (code?: number) => {
    wire.close(code);
    over();
  };
  let silence = setTimeout(end, SILENCE);
  wire.onclose = over;
  wire.onmessage = ({ data }) => {
    clearTimeout(silence);
    silence = setTimeout(end, SILENCE);
    const message = read(data);
    if (message === null) {
      end(VIOLATION);
    } else {
      take(message, wire, hearer);
    }
  };
  wire.send(hello);
}
