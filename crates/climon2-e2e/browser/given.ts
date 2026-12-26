// A page that is given a session's bytes directly: the page's own script,
// with a socket of the test's in place of the web monitor's. On it come
// bytes that the web monitor would never let pass, so that what the page
// does with them is seen by itself, and what the page sends is kept. The test
// may tell it more messages too (`tell` of fed.ts), and end the socket
// (`ends`). A web view that is fed messages alone is in fed.ts.
import { type Page, expect } from "@playwright/test";
import { BINDINGS, PREFERENCES, SETUP } from "./fed";
import type { WebMonitor } from "./web-monitor";

declare global {
  /** What the page sent on the test's socket: text, and the input of a binary message. */
  var sent: string[];
  /** Gives the page more bytes of the session on the test's socket. */
  var gives: (output: string) => void;
}

/** The size of the session that the page is given. */
export const COLUMNS = 60;
export const ROWS = 10;

/** Opens the page of `web`, has it show a session on a socket of the test's, and gives it `output` as that session's. `older` says that the session's older output was left out. */
export async function given(page: Page, web: WebMonitor, output: string, older = false): Promise<void> {
  await page.goto(web.address);
  const script = await page.locator("script[type=module]").getAttribute("src");
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  const size = { columns: COLUMNS, rows: ROWS };
  await page.evaluate(
    async ({ script, output, size, setup, bindings, preferences, older }) => {
      const { signedIn } = await import(script);
      globalThis.sent = [];
      const socket = {
        onmessage: null as ((event: object) => void) | null,
        onclose: null as ((event: object) => void) | null,
        send: (data: string | Uint8Array) =>
          sent.push(typeof data === "string" ? data : `input ${String.fromCharCode(...data.slice(5))}`),
        close: () => sent.push("closed"),
      };
      signedIn(socket, () => {});
      const says = (message: object) => socket.onmessage?.({ data: JSON.stringify(message) });
      globalThis.says = says;
      globalThis.ends = (code) => socket.onclose?.({ code });
      says(setup);
      says(bindings);
      says(preferences);
      const selected = { control: "controlling", message: null, older_omitted: older };
      says({ type: "selection", session: "1", view: "live", ...selected });
      says({ type: "show", restoration: 1, session: "1", ...size });
      // In messages that are no longer than the protocol allows, as the web monitor sends them.
      globalThis.gives = (output) => {
        const { buffer } = new TextEncoder().encode(output);
        for (let from = 0; from < buffer.byteLength; from += 65_536) {
          socket.onmessage?.({ data: buffer.slice(from, from + 65_536) });
        }
      };
      gives(output);
    },
    { script: script as string, output, size, setup: SETUP, bindings: BINDINGS, preferences: PREFERENCES, older },
  );
  // The load screen lies over the page until it has faded: the pointer then reaches the terminal.
  await expect(page.locator("#load-screen")).toBeHidden();
}

/** What the page sent as input, in order. */
export function input(page: Page): Promise<string[]> {
  return page.evaluate(() => sent.filter((one) => !one.startsWith("{")));
}
