// The impostor stand-in for a page test (spec #1300, Testing Decisions):
// the test tool `climon2-page-impostor`, which is
// `climon2_test_term::impostor` of the Rust tests. It answers at loopback
// ports where nothing else listens: at a web monitor's, while that one is
// stopped, where it serves a page that leaves a worker and a cache behind;
// or at a port of its own, as a hostile site whose pages try to use a web
// monitor through the browser that shows them.
import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";

/** What the program prints once it listens. */
const LISTENING = "listening\n";

export class Impostor {
  private constructor(private readonly process: ChildProcess) {}

  /** Starts one that answers at each of `ports`, on every loopback address. */
  static async start(ports: readonly number[]): Promise<Impostor> {
    const program = process.env.CLIMON2_PAGE_IMPOSTOR;
    if (!program) {
      throw new Error("CLIMON2_PAGE_IMPOSTOR is not set: run these tests with cargo xtask page-tests");
    }
    const child = spawn(program, ports.map(String), { stdio: ["pipe", "pipe", "pipe"] });
    let printed = "";
    for (const stream of [child.stdout, child.stderr]) {
      stream.setEncoding("utf8").on("data", (text: string) => {
        printed += text;
      });
    }
    const ended = once(child, "exit").then(() => {
      throw new Error(`the impostor stand-in did not listen on ${ports}: ${printed}`);
    });
    const listens = new Promise<void>((resolve) => {
      child.stdout.on("data", () => {
        if (printed.startsWith(LISTENING)) {
          resolve();
        }
      });
    });
    await Promise.race([listens, ended]);
    ended.catch(() => {});
    return new Impostor(child);
  }

  /** Stops it. Its ports are free again when this returns. */
  async stop(): Promise<void> {
    if (this.process.exitCode !== null || this.process.signalCode !== null) {
      return;
    }
    const exited = once(this.process, "exit");
    this.process.stdin?.end();
    await exited;
  }
}
