// What each page of a test and its web monitor sent each other last, for the
// record of a test that fails (kept.ts): how much of the session came to the
// page, and how much of it the page said that it drew (#2314, #2452). It is
// heard from the start of every test, and is numbers and the words of the
// protocol alone: no text of a session, no name and no secret.
import type { Browser, BrowserContext, Page, WebSocket } from "@playwright/test";

/** The views of a `selection`, as the web view protocol has them. */
const VIEWS = ["none", "live", "history", "placeholder", "empty", "too_large"];

/** One connection of a page. */
interface Connection {
  open: boolean;
  /** What the latest `selection` said: the view, and the session it is of. */
  selection?: { view: string; session: unknown };
  /** The latest `show`, with the bytes that came after it. */
  show?: { restoration: unknown; session: unknown; bytes: number };
  /** The page's latest `ack`. */
  ack?: { restoration: unknown; bytes: unknown };
  /** How many sessions the page has asked for. */
  asked: number;
}

/** `payload` as a message of the protocol: a hostile web monitor sends anything. */
function message(payload: string): Record<string, unknown> {
  try {
    return Object(JSON.parse(payload));
  } catch {
    return {};
  }
}

/** A number of the protocol, and nothing else that stands in its place. */
function number(value: unknown): string {
  return typeof value === "number" ? `${value}` : "no number";
}

function came(connection: Connection, payload: string | Buffer): void {
  if (typeof payload !== "string") {
    if (connection.show) {
      connection.show.bytes += payload.length;
    }
    return;
  }
  const { type, view, session, restoration } = message(payload);
  if (type === "selection") {
    connection.selection = { view: VIEWS.find((one) => one === view) ?? "unknown", session };
  }
  if (type === "show") {
    connection.show = { restoration, session, bytes: 0 };
  }
}

function went(connection: Connection, payload: string | Buffer): void {
  if (typeof payload !== "string") {
    return;
  }
  const { type, restoration, bytes } = message(payload);
  if (type === "ack") {
    connection.ack = { restoration, bytes };
  }
  if (type === "session_select") {
    connection.asked += 1;
  }
}

/** What `connection` had come to, on a line. */
function told({ open, asked, selection, show, ack }: Connection): string {
  const parts = [
    open ? "open" : "closed",
    `asked for a session ${asked} times`,
    selection ? `selection ${selection.view}` : "no selection",
  ];
  if (!show) {
    return [...parts, "nothing to draw came"].join(", ");
  }
  if (selection) {
    parts.push(show.session === selection.session ? "whose show came" : "whose show did not come");
  }
  parts.push(`last show ${number(show.restoration)} with ${show.bytes} bytes`);
  parts.push(ack ? `drawn up to ${number(ack.bytes)} bytes of show ${number(ack.restoration)}` : "nothing drawn");
  return parts.join(", ");
}

export class Exchanges {
  private readonly pages = new Map<Page, Connection[]>();
  private readonly hears = (page: Page) => {
    page.on("websocket", (socket) => this.connected(page, socket));
  };
  private readonly joins = (context: BrowserContext) => {
    context.on("page", this.hears);
  };

  /** Listens to every page that `browser` opens from now on. */
  constructor(private readonly browser: Browser) {
    for (const context of browser.contexts()) {
      this.joins(context);
      context.pages().forEach(this.hears);
    }
    browser.on("context", this.joins);
  }

  private connected(page: Page, socket: WebSocket): void {
    const connection: Connection = { open: true, asked: 0 };
    this.pages.set(page, [...(this.pages.get(page) ?? []), connection]);
    socket.on("framereceived", ({ payload }) => came(connection, payload));
    socket.on("framesent", ({ payload }) => went(connection, payload));
    socket.on("close", () => {
      connection.open = false;
    });
  }

  /** What each connection of `page` had come to, a line for each, in the order they were made. */
  of(page: Page): string[] {
    return (this.pages.get(page) ?? []).map((one, at) => `connection ${at + 1}: ${told(one)}`);
  }

  /** Hears of no more contexts. Those of its test close with the test. */
  ends(): void {
    this.browser.off("context", this.joins);
  }
}
