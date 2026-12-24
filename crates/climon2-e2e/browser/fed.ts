// A web view that a test feeds: the page's own script, given a socket of the
// test's, on which the test sends what the web monitor would. It is for what
// real sessions cannot be brought to, such as every status, and for text
// that must be there at a moment the test chooses.
import type { Page } from "@playwright/test";
import type { WebMonitor } from "./web-monitor";

/** The preferences of a user who chose none, as the web monitor tells them. */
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
  first_run_hint_shown: false,
  strip_decorations: true,
  screen_reader_mode: false,
  minimum_contrast: false,
  phone_zoom: false,
};

/** A row of `sessions` for `session`, with `rest` in place of what a plain one has. */
export function row(session: string, rest: object = {}): object {
  const annotations = { name: null, colour: null, note: null, annotate: null };
  const status = { state: "idle", letter: "I", status: "Idle", changed: 1, order: 3 };
  const kept = { history: false, copy: null, delete: "terminate" };
  return { session, title: null, command: "bash", ...annotations, ...status, ...kept, ...rest };
}

/** A whole list of `rows`. */
export function sessions(rows: object[]): object {
  return { type: "sessions", rows, gone: [], complete: true };
}

/** Has `page`, which is loaded, show a web view that is told `messages`. */
export async function feed(page: Page, messages: object[]): Promise<void> {
  const script = await page.locator("script[type=module]").getAttribute("src");
  await page.evaluate(
    async ([script, messages]) => {
      const { signedIn } = await import(script as string);
      const socket = { onmessage: null as ((event: object) => void) | null, send() {}, close() {} };
      signedIn(socket, () => {});
      for (const message of messages) {
        socket.onmessage?.({ data: JSON.stringify(message) });
      }
    },
    [script, messages] as const,
  );
}

/** Loads the page of `web` and has it show a web view that is told `messages`. */
export async function fed(page: Page, web: WebMonitor, messages: object[]): Promise<void> {
  await page.goto(web.address);
  // The page's own start is over.
  await page.getByRole("heading", { name: "Pair this browser" }).waitFor();
  await feed(page, messages);
}
