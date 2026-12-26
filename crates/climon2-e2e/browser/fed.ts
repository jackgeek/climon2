// A web view that a test feeds: the page's own script, given a socket of the
// test's, on which the test sends what the web monitor would. It is for what
// real sessions cannot be brought to, such as every status, and for text
// that must be there at a moment the test chooses.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import type { WebMonitor } from "./web-monitor";

declare global {
  /** Tells the page one more message on the test's socket. */
  var says: (message: object) => void;
  /** Ends the test's socket as the web monitor does when it closes it with `code`, or as one that ends with none. */
  var ends: (code?: number) => void;
}

/** The preferences of a user who chose none and has seen the first-run hint, as the web monitor tells them. */
export const PREFERENCES = {
  type: "preferences",
  key_mode: "direct",
  sidebar: "expanded",
  sidebar_width: 250,
  annotations_height: 240,
  drawers_hidden: false,
  font_size_wide: 13,
  font_size_phone: 12,
  key_row: ["sessions.large", "web.settings"],
  bell: false,
  first_run_hint_shown: true,
  strip_decorations: true,
  screen_reader_mode: false,
  minimum_contrast: false,
  phone_zoom: false,
};

/** What the web monitor says first, for a user who set none of it. */
export const SETUP = {
  type: "setup",
  browser: "5f2c91ab",
  address: "http://localhost:7280",
  wide_from_px: 700,
  header_items: null,
  strip_items: null,
  show_key_hints: true,
  limits: { clipboard_bytes: 1_048_576 },
  notifications: true,
};

/** The default keys, as the monitor library generates them for its case file, and as the web monitor tells them. */
export const BINDINGS = (() => {
  type Bound = { keymap: string; id: string; scope: string; keys: string[] };
  type Named = { id: string; name: string; session: string | null };
  const file = join(__dirname, "../../climon2-monitor/key-and-search-cases.json");
  const { commands: named, bindings }: { commands: Named[]; bindings: Bound[] } = JSON.parse(readFileSync(file, "utf8"));
  const commands = bindings
    .filter(({ keymap }) => keymap === "default")
    .map(({ id, scope, keys }) => ({
      ...(named.find((command) => command.id === id) as Named),
      // The case file has no groups. The key bindings screen lists them as one.
      group: "Commands",
      scope,
      source: "default",
      ignored: false,
      keys: keys.map((key) => ({ key, source: "default", warnings: [] })),
    }));
  return { type: "bindings", prefix: "Ctrl+5", take_control: "T", commands, notice: null };
})();

/** A row of `sessions` for `session`, with `rest` in place of what a plain one has. */
export function row(session: string, rest: object = {}): object {
  const annotations = { name: null, colour: null, note: null, annotate: null };
  const status = { state: "idle", letter: "I", status: "Idle", changed: 1, order: 3 };
  const kept = { history: false, copy: null, delete: "terminate", delete_label: "Terminate and remove", delete_error: null };
  return { session, machine: null, title: null, command: "bash", ...annotations, ...status, ...kept, ...rest };
}

/** A row of `relays` for the relay with the key `relay`, called `name`, whose link is up, with `rest` in place of what such a one has. */
export function relay(relay: string, name: string, rest: object = {}): object {
  const link = { down: false, state: "linked", label: "linked", reason: null, commands: ["pair", "edit", "disconnect", "forget"] };
  const facts = { version: "0.4.1", address: `${name}.lan:7222`, last_linked: "2026-12-24", fingerprint: "1a2b-3c4d-5e6f-7a8b", paired: "2026-11-27" };
  return { relay, name, ...link, ...facts, ...rest };
}

/** A whole list of `rows`. */
export function sessions(rows: object[]): object {
  return { type: "sessions", rows, gone: [], complete: true };
}

/** Has `page`, which is loaded, show a web view that is told `SETUP`, `BINDINGS` and then `messages`. What the page sends is kept (`asked`). */
export async function feed(page: Page, messages: object[]): Promise<void> {
  const script = await page.locator("script[type=module]").getAttribute("src");
  await page.evaluate(
    async ([script, messages]) => {
      const { signedIn } = await import(script as string);
      globalThis.sent = [];
      const socket = {
        onmessage: null as ((event: object) => void) | null,
        onclose: null as ((event: object) => void) | null,
        send: (message: string) => sent.push(message),
        close(code?: number) {
          // The page takes only whole messages of the protocol.
          if (code === 4007) {
            throw new Error("the test told the page what the protocol does not allow");
          }
        },
      };
      signedIn(socket, () => {});
      globalThis.says = (message) => socket.onmessage?.({ data: JSON.stringify(message) });
      globalThis.ends = (code) => socket.onclose?.({ code });
      globalThis.gives = (output) => socket.onmessage?.({ data: new TextEncoder().encode(output).buffer });
      messages.forEach(says);
    },
    [script, [SETUP, BINDINGS, ...messages]] as const,
  );
}

/** Tells the web view that `feed` made `messages` too. */
export function tell(page: Page, messages: object[]): Promise<void> {
  return page.evaluate((messages) => messages.forEach(says), messages);
}

/** The messages of `type` that the web view of `feed` sent, in order. */
export async function asked(page: Page, type: string): Promise<Record<string, unknown>[]> {
  const all: Record<string, unknown>[] = await page.evaluate(() => sent.map((one) => JSON.parse(one)));
  return all.filter((message) => message.type === type);
}

/** Loads the page of `web` and has it show a web view that is told `messages`. */
export async function fed(page: Page, web: WebMonitor, messages: object[]): Promise<void> {
  await page.goto(web.address);
  // The page's own start is over.
  await page.getByRole("heading", { name: "Pair this browser" }).waitFor();
  await feed(page, messages);
}
