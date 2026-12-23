// A transport that supplies no HTTPS: the browser reaches the web monitor
// through it at a public address over plain HTTP, where a browser gives a
// page no secure context. It is the browser's proxy, and passes every
// request on to the web monitor on loopback as the browser made it, `Host`
// included. The web monitor is the real one and so is every answer.
import { type IncomingMessage, type Server, createServer, request } from "node:http";
import { type AddressInfo, connect } from "node:net";
import type { Duplex } from "node:stream";

const LOOPBACK = "127.0.0.1";

export class PlainTransport {
  /**
   * Everything the browser asked of it, in order, whether or not it was
   * answered: the method and the path, and for a tunnel, which a browser
   * asks for to open a socket, `CONNECT` and the host.
   */
  readonly asked: string[] = [];

  private constructor(private readonly server: Server) {}

  /** Starts one that passes everything on to the web monitor on `port`. */
  static async start(port: number): Promise<PlainTransport> {
    const server = createServer();
    const transport = new PlainTransport(server);
    server.on("request", (asked, answer) => {
      const { pathname, search } = new URL(asked.url as string);
      const path = `${pathname}${search}`;
      transport.asked.push(`${asked.method} ${path}`);
      const { "proxy-connection": _, ...headers } = asked.headers;
      const passed = request(
        { host: LOOPBACK, port, method: asked.method, path, headers },
        (got) => {
          answer.writeHead(got.statusCode as number, got.rawHeaders);
          got.pipe(answer);
        },
      );
      passed.on("error", () => answer.destroy());
      asked.pipe(passed);
    });
    server.on("connect", (asked: IncomingMessage, browser: Duplex, head: Buffer) => {
      transport.asked.push(`CONNECT ${asked.url}`);
      const passed = connect(port, LOOPBACK, () => {
        browser.write("HTTP/1.1 200 Connection Established\r\n\r\n");
        passed.write(head);
        passed.pipe(browser);
        browser.pipe(passed);
      });
      passed.on("error", () => browser.destroy());
      browser.on("error", () => passed.destroy());
    });
    await new Promise<void>((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, LOOPBACK, resolve);
    });
    return transport;
  }

  /** Where a browser finds it, as a proxy. */
  get address(): string {
    const { port } = this.server.address() as AddressInfo;
    return `http://${LOOPBACK}:${port}`;
  }

  /** Stops it, and ends what it still carries. */
  async stop(): Promise<void> {
    const closed = new Promise((resolve) => this.server.close(resolve));
    this.server.closeAllConnections();
    await closed;
  }
}
