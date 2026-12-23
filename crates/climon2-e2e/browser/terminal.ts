// A command of the test's climon2 home in a terminal, such as
// `c2 web pair` with its approval dialog. The terminal is the one that the
// Rust tests use, run by the program `climon2-page-terminal`, so a page
// test waits for the screen and for the dialog exactly as they do.
import { type ChildProcess, spawn } from "node:child_process";
import { createInterface } from "node:readline";

/** What the program answers to one line. */
interface Answer {
  screen?: string;
  status?: number;
  error?: string;
}

export class Terminal {
  /** Who waits for an answer, the first asked first. */
  private readonly asked: { resolve: (answer: Answer) => void; reject: (error: Error) => void }[] =
    [];
  private over: Error | undefined;

  private constructor(private readonly process: ChildProcess) {
    const lines = createInterface({ input: process.stdout as NodeJS.ReadableStream });
    lines.on("line", (line) => this.asked.shift()?.resolve(JSON.parse(line)));
    let said = "";
    process.stderr?.setEncoding("utf8").on("data", (text: string) => {
      said += text;
    });
    const end = (why: string) => {
      this.over = new Error(`the terminal is over: ${why} ${said}`);
      for (const { reject } of this.asked.splice(0)) {
        reject(this.over);
      }
    };
    process.on("error", (error) => end(error.message));
    process.on("exit", (code, signal) => end(`it ended with ${code ?? signal}`));
  }

  /**
   * Runs `program` with `args` in a terminal of 30 rows and 120 columns, in
   * `folder` and with the environment `env`.
   */
  static start(program: string, args: string[], folder: string, env: NodeJS.ProcessEnv): Terminal {
    const tool = process.env.CLIMON2_PAGE_TERMINAL;
    if (!tool) {
      throw new Error("CLIMON2_PAGE_TERMINAL is not set: run these tests with cargo xtask page-tests");
    }
    const child = spawn(tool, [program, ...args], { cwd: folder, env, stdio: "pipe" });
    return new Terminal(child);
  }

  /** Has the program do `request`, and fails with what it could not do. */
  private async ask(request: object): Promise<Answer> {
    const answer = await new Promise<Answer>((resolve, reject) => {
      if (this.over) {
        reject(this.over);
        return;
      }
      this.asked.push({ resolve, reject });
      this.process.stdin?.write(`${JSON.stringify(request)}\n`);
    });
    if (answer.error !== undefined) {
      throw new Error(`the terminal: ${answer.error}\n${answer.screen}`);
    }
    return answer;
  }

  /** Waits until the screen shows `text`, and returns the screen. */
  async shows(text: string): Promise<string> {
    return (await this.ask({ do: "wait", text })).screen as string;
  }

  /** What the screen shows now. */
  async screen(): Promise<string> {
    return (await this.ask({ do: "screen" })).screen as string;
  }

  /** Types `text`. */
  async send(text: string): Promise<void> {
    await this.ask({ do: "send", text });
  }

  /**
   * Waits until the approval dialog of `c2 web pair` reads its keys: what
   * is sent after this is taken. Cancel is then chosen, as at the start.
   */
  async dialogReadsKeys(): Promise<void> {
    await this.ask({ do: "dialog" });
  }

  /** Presses the left mouse button at a cell of the screen, counted from 0. */
  async press(row: number, column: number): Promise<void> {
    await this.ask({ do: "press", row, column });
  }

  /** Releases the left mouse button at a cell of the screen. */
  async release(row: number, column: number): Promise<void> {
    await this.ask({ do: "release", row, column });
  }

  /** Waits until the command ends, and returns its status. */
  async exit(): Promise<number> {
    return (await this.ask({ do: "exit" })).status as number;
  }

  /** Ends the terminal, and its command with it. */
  end(): void {
    this.process.stdin?.end();
  }
}
