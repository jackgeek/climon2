// What a page and its web monitor said to each other on the page's
// connection, as the browser saw it. A test reads it to know what has come
// to the page that the page has not drawn yet.
import type { Page } from "@playwright/test";

/** A `show`, as the web view protocol has it. */
interface Show {
  restoration: number;
  session: string;
  columns: number;
  rows: number;
}

export class Frames {
  /** Each `show` that came, in order, with the terminal bytes that came after it. */
  readonly shows: (Show & { bytes: string })[] = [];
  /** The number of the picture that each binary message of the page named, in order, and its input. */
  readonly typed: [restoration: number, input: string][] = [];

  /** Listens to `page`, which has not connected yet. */
  constructor(page: Page) {
    page.on("websocket", (socket) => {
      socket.on("framereceived", ({ payload }) => this.came(payload));
      socket.on("framesent", ({ payload }) => {
        if (typeof payload !== "string") {
          this.typed.push([payload.readUInt32BE(0), payload.toString("utf8", 5)]);
        }
      });
    });
  }

  private came(payload: string | Buffer): void {
    if (typeof payload !== "string") {
      this.shows[this.shows.length - 1].bytes += payload.toString("latin1");
      return;
    }
    const message = JSON.parse(payload);
    if (message.type === "show") {
      this.shows.push({ ...message, bytes: "" });
    }
  }

  /** The latest `show`. */
  get latest() {
    return this.shows[this.shows.length - 1];
  }
}
