// The transport stand-in for a page test (spec #1300, Testing Decisions):
// the test tool `climon2-page-transport`, which is
// `climon2_transport_stand_in` of the Rust tests. It gives the test's web
// monitor a public address over HTTPS on this machine, and can change one
// byte of a file on its way to the browser.
//
// The address's host name exists nowhere, so the browser reaches the front
// through a proxy of the test's, which carries a connection for that
// address to the front and no other. The front's certificate is made for
// each test, and nothing vouches for it, so the browser is told to take it.
// What a page test shows through the stand-in is what the page and the web
// monitor do at a public address, not how a browser judges a certificate.
import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";
import { type IncomingMessage, type Server, createServer } from "node:http";
import { type AddressInfo, connect } from "node:net";
import { createInterface } from "node:readline";
import type { Duplex } from "node:stream";
import { test as base } from "./harness";

const LOOPBACK = "127.0.0.1";

/** The host name of the public address. No such name exists. */
const NAME = "climon2.example";

export class Transport {
  private constructor(
    private readonly process: ChildProcess,
    private readonly lines: AsyncIterator<string>,
    private readonly proxied: Server,
    /** Each connection that the proxy still carries, at both of its ends. */
    private readonly carrying: Set<Duplex>,
    /** The public address, as the `web.addresses` setting names it and a browser opens it. */
    readonly address: string,
  ) {}

  /**
   * Starts one. With `changes`, it changes one byte of each file whose
   * path ends so, on its way to the browser.
   */
  static async start(changes?: string): Promise<Transport> {
    const program = process.env.CLIMON2_PAGE_TRANSPORT;
    if (!program) {
      throw new Error("CLIMON2_PAGE_TRANSPORT is not set: run these tests with cargo xtask page-tests");
    }
    const args = changes === undefined ? [NAME] : [NAME, changes];
    const child = spawn(program, args, { stdio: ["pipe", "pipe", "inherit"] });
    const lines = createInterface({ input: child.stdout as NodeJS.ReadableStream });
    const printed = lines[Symbol.asyncIterator]();
    const address = await Transport.said(printed, "address");
    const front = Number(await Transport.said(printed, "front"));

    // The proxy: a connection for the public address goes to the front.
    const proxied = createServer((_, answer) => answer.writeHead(502).end());
    const carrying = new Set<Duplex>();
    const kept = (end: Duplex) => {
      carrying.add(end);
      end.once("close", () => carrying.delete(end));
    };
    proxied.on("connect", (asked: IncomingMessage, browser: Duplex, head: Buffer) => {
      if (asked.url !== new URL(address).host) {
        browser.destroy();
        return;
      }
      kept(browser);
      const carried = connect(front, LOOPBACK, () => {
        browser.write("HTTP/1.1 200 Connection Established\r\n\r\n");
        carried.write(head);
        carried.pipe(browser);
        browser.pipe(carried);
      });
      kept(carried);
      carried.on("error", () => browser.destroy());
      browser.on("error", () => carried.destroy());
    });
    await new Promise<void>((resolve, reject) => {
      proxied.once("error", reject);
      proxied.listen(0, LOOPBACK, resolve);
    });
    return new Transport(child, printed, proxied, carrying, address);
  }

  /** What follows `word` on the next line the program prints. */
  private static async said(lines: AsyncIterator<string>, word: string): Promise<string> {
    const { value, done } = await lines.next();
    if (done || !`${value}`.startsWith(word)) {
      throw new Error(`the transport stand-in did not say ${word}: ${value}`);
    }
    return `${value}`.slice(word.length).trim();
  }

  /** Has it carry to the web monitor that listens on `port`. */
  async forwardTo(port: number): Promise<void> {
    this.process.stdin?.write(`${port}\n`);
    await Transport.said(this.lines, "forwarding");
  }

  /** Where a browser finds the proxy that brings it to the public address. */
  get proxy(): string {
    const { port } = this.proxied.address() as AddressInfo;
    return `http://${LOOPBACK}:${port}`;
  }

  /** Stops it, and ends what it still carries. */
  async stop(): Promise<void> {
    const closed = new Promise((resolve) => this.proxied.close(resolve));
    this.proxied.closeAllConnections();
    // A browser keeps its way through a proxy open, which the server does
    // not count among its own connections.
    for (const end of this.carrying) {
      end.destroy();
    }
    await closed;
    if (this.process.exitCode === null && this.process.signalCode === null) {
      const exited = once(this.process, "exit");
      this.process.stdin?.end();
      await exited;
    }
  }
}

/**
 * The tests whose web monitor lists the public address of a transport
 * stand-in, and whose browser reaches that address through it:
 * `transport.address` is where the page is opened. With `changes`, the
 * stand-in changes one byte of each file whose path ends so.
 */
export function carried(changes?: string) {
  return base.extend<{ transport: Transport }>({
    transport: async ({}, use) => {
      const transport = await Transport.start(changes);
      await use(transport);
      await transport.stop();
    },
    addresses: async ({ transport }, use) => {
      await use([transport.address]);
    },
    web: async ({ web, transport }, use) => {
      await transport.forwardTo(web.port);
      await use(web);
    },
    proxy: async ({ transport }, use) => {
      await use({ server: transport.proxy, bypass: "localhost" });
    },
    ignoreHTTPSErrors: true,
  });
}
