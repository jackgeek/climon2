// What a page test needs to know of the page's content security policy:
// what the browser refused the page, what the page reported of it, and what
// the web monitor recorded.
import type { Page } from "@playwright/test";
import type { WebMonitor } from "./web-monitor";

/** The policy of every answer, written out by hand from resolution #1014, items 7 to 9. */
export const POLICY =
  "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; " +
  "connect-src 'self'; img-src 'self' data:; font-src 'self'; manifest-src 'self'; " +
  "worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; " +
  "require-trusted-types-for 'script'; trusted-types climon2-worker";

declare global {
  /** The directive of each policy violation that the browser told the page of, in order. */
  var violations: string[];
}

/**
 * Has every document that `page` loads from now on keep the directive of
 * each violation the browser tells it of, from before its first script.
 */
export async function keepViolations(page: Page): Promise<void> {
  await page.addInitScript(() => {
    globalThis.violations = [];
    document.addEventListener("securitypolicyviolation", (event) => {
      globalThis.violations.push(event.effectiveDirective);
    });
  });
}

/** The directives of the violations that the browser told `page` of so far. */
export function violations(page: Page): Promise<string[]> {
  return page.evaluate(() => globalThis.violations);
}

/** A report of a violation, as the page sends it. */
export interface Report {
  directive: string;
  blocked: string;
}

/** Every address that `page` asks for and every report it sends, from now on. */
export class Asked {
  /** Each request and each socket, by its address, in order. */
  readonly addresses: string[] = [];
  /** The address of each socket. */
  readonly sockets: string[] = [];
  /** Each report of a violation that the page sent, with the socket it was sent on. */
  readonly reports: (Report & { socket: string })[] = [];

  constructor(page: Page) {
    page.on("request", (request) => this.addresses.push(request.url()));
    page.on("websocket", (socket) => {
      this.addresses.push(socket.url());
      this.sockets.push(socket.url());
      socket.on("framesent", ({ payload }) => {
        const message = typeof payload === "string" ? JSON.parse(payload) : {};
        if (message.type === "policy_violation") {
          const { directive, blocked } = message;
          this.reports.push({ directive, blocked, socket: socket.url() });
        }
      });
    });
  }

  /** Which of the addresses asked for are not below `origin`, over HTTP or over a socket. */
  elsewhere(origin: string): string[] {
    const own = [`${origin}/`, `${origin.replace(/^http/, "ws")}/`];
    return this.addresses.filter((address) => !own.some((start) => address.startsWith(start)));
  }
}

/**
 * The records of a policy violation in the log of `web`, each from its
 * message on, without the browser ID.
 */
export async function recorded(web: WebMonitor): Promise<string[]> {
  const lines = (await web.log()).split("\n");
  return lines
    .filter((line) => line.includes("policy violation"))
    .map((line) => line.slice(line.indexOf("policy violation")).replace(/ browser="[0-9a-f]{8}"/, ""));
}
