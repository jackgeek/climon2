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

  /** Each size that the page reported and that was another than the last, in order. */
  readonly sizes: { columns: number; rows: number }[] = [];
  /** The size that the page reported last: null with no room for a session. */
  room: { columns: number; rows: number } | null | undefined;
  /** How much of its session the page last said that it shows. */
  presence: string | undefined;
  /** Whether the page last said that it can be seen. */
  visible: boolean | undefined;
  /** Whether the page last said that it is scrolled back. */
  scrolled: boolean | undefined;
  /** The type of each request about a session that the page sent, in order. */
  readonly requests: string[] = [];
  /** How often the page said that its user did something that sends nothing else. */
  acted = 0;
  /** What the page last answered for a toast. */
  toasted: string | undefined;
  /** The status of each session that the page was told of, by its session reference. */
  readonly states: Record<string, string> = {};
  /** The latest acknowledgement: how many bytes of which `show` are drawn. */
  private acknowledged = { restoration: 0, bytes: 0 };

  /** Listens to `page`, which has not connected yet. */
  constructor(page: Page) {
    page.on("websocket", (socket) => {
      socket.on("framereceived", ({ payload }) => this.came(payload));
      socket.on("framesent", ({ payload }) => {
        if (typeof payload !== "string") {
          this.typed.push([payload.readUInt32BE(0), payload.toString("utf8", 5)]);
        } else {
          this.said(JSON.parse(payload));
        }
      });
    });
  }

  private said({ type, size, visible, presence, scrolled, restoration, bytes, report }: Record<string, any>): void {
    if (type === "hello") {
      this.visible = report.visible;
      this.presence = report.presence;
      this.scrolled = report.scrolled;
    }
    if (type === "ack") {
      this.acknowledged = { restoration, bytes };
    }
    if (type === "acted") {
      this.acted += 1;
    }
    if (type.startsWith("toast_")) {
      this.toasted = type;
    }
    if (type.startsWith("session_")) {
      this.requests.push(type);
    }
    if (type === "report") {
      this.visible = visible;
      this.presence = presence;
      this.scrolled = scrolled;
      this.room = size;
      const last = this.sizes[this.sizes.length - 1];
      if (size && !(last && last.columns === size.columns && last.rows === size.rows)) {
        this.sizes.push(size);
      }
    }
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
    if (message.type === "sessions") {
      for (const { session, state } of message.rows) {
        this.states[session] = state;
      }
    }
  }

  /** Whether the page has drawn `text`, and all else that has come to it. */
  drew(text: string): boolean {
    const { restoration, bytes } = this.latest;
    const { acknowledged } = this;
    return (
      bytes.includes(text) &&
      acknowledged.restoration === restoration &&
      acknowledged.bytes === bytes.length
    );
  }

  /** The latest `show`. */
  get latest() {
    return this.shows[this.shows.length - 1];
  }
}
