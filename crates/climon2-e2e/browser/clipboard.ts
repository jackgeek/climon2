// The device's clipboard, for a test of the command Copy session clipboard:
// each write that the page begins is kept in the page, with when it began
// and what it ended with, and never reaches the clipboard of the computer
// that the test runs on, which its user has in use. And what a page and its
// web monitor said to each other, to find a copy that crossed.
import type { Page } from "@playwright/test";

/** A write of the clipboard that the page began. */
export type Write = {
  /** The event in whose turn it began, such as `keydown`: null when in none. */
  during: string | null;
  /** Whether the browser took what the user just did for the user's own act then, as it asks of a write. */
  active: boolean;
  /** How many items it had, and the types of the first. */
  items: number;
  types: readonly string[];
  /** What it ended with: the whole text, null when its text never came, and undefined while it has not ended. */
  text?: string | null;
};

declare global {
  /** The writes of the clipboard that the page began, in order. */
  var clipboardWrites: Write[];
}

/**
 * What the browser of a test does with a write: it `takes` the text once it
 * is there, as a browser does, `refuses` every write, or has `none`: no
 * clipboard function at all.
 */
export type Browser = "takes" | "refuses" | "none";

/** Has `page`, which has loaded nothing yet, keep the clipboard writes that it begins, in a browser that does `browser`. */
export async function keepsWrites(page: Page, browser: Browser = "takes"): Promise<void> {
  await page.addInitScript((browser) => {
    if (browser === "none") {
      Object.defineProperty(Navigator.prototype, "clipboard", { get: () => undefined });
      return;
    }
    globalThis.clipboardWrites = [];
    // No other way to the clipboard is the command's.
    navigator.clipboard.writeText = () => Promise.reject(new DOMException("not the command's", "NotAllowedError"));
    navigator.clipboard.write = async (items) => {
      const write: Write = {
        during: window.event?.type ?? null,
        active: navigator.userActivation.isActive,
        items: items.length,
        types: items[0].types,
      };
      clipboardWrites.push(write);
      if (browser === "refuses") {
        throw new DOMException("not allowed", "NotAllowedError");
      }
      try {
        write.text = await (await items[0].getType("text/plain")).text();
      } catch (nothing) {
        write.text = null;
        throw nothing;
      }
    };
  }, browser);
}

/** The clipboard writes that `page` began so far. */
export const writes = (page: Page): Promise<Write[]> => page.evaluate(() => clipboardWrites);

/** Every message that a page and its web monitor sent each other, as the browser saw them: text as it is, and bytes as text. */
export class Wire {
  readonly sent: string[] = [];
  readonly came: string[] = [];

  /** Listens to `page`, which has not connected yet. */
  constructor(page: Page) {
    // Playwright's Firefox hands a text message over with each byte of its UTF-8 as one character. Text that is such bytes is read as them.
    const text = (payload: string | Buffer) => {
      if (typeof payload !== "string") {
        return payload.toString("utf8");
      }
      const read = Buffer.from(payload, "latin1").toString("utf8");
      return /^[\x00-\xff]*$/.test(payload) && !read.includes("\ufffd") ? read : payload;
    };
    page.on("websocket", (socket) => {
      socket.on("framesent", ({ payload }) => this.sent.push(text(payload)));
      socket.on("framereceived", ({ payload }) => this.came.push(text(payload)));
    });
  }

  /** The messages of `type` among `messages`, which are its own `sent` or `came`. */
  static of(messages: readonly string[], type: string): Record<string, unknown>[] {
    const told = messages.filter((one) => one.startsWith("{")).map((one) => JSON.parse(one));
    return told.filter((message) => message.type === type);
  }

  /** Which of `texts` came to the page in any message, as they are or in base64. */
  crossed(texts: readonly string[]): string[] {
    const all = this.came.join("\n");
    return texts.filter((text) => all.includes(text) || all.includes(Buffer.from(text).toString("base64")));
  }
}
