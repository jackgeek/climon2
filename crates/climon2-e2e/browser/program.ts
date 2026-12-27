// A program in a session of the test's climon2 home that does what the test
// says: it writes what the test gives it, byte for byte, and keeps all that
// is typed into it. Each thing it is told waits for the one before it, and
// for nothing else.
import { execFile } from "node:child_process";
import { appendFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "@playwright/test";
import type { Used } from "./blanket";
import { type WebMonitor, contents, waitFor } from "./web-monitor";

export class Program {
  private written = 0;

  private constructor(
    private readonly folder: string,
    /** The session's title, which its row in the list shows. */
    readonly title: string,
    /** The session's ID. */
    readonly session: string,
  ) {}

  /** Starts it in a session of `web` with the title `title`, whose clock stands `later` ms after that of the others. */
  static async start(web: WebMonitor, title: string, used: Used, later = 0): Promise<Program> {
    used.sessionText(title);
    const named = join(web.folder, title);
    const tell = (command: string) => appendFile(`${named}.told`, `${command}\n`);
    await promisify(execFile)("mkfifo", [`${named}.told`]);
    // Its shell holds the pipe open, so nothing told is lost between two reads.
    const session = await web.session(
      `printf '\\033]2;${title}\\007'; stty raw -echo; cat </dev/tty >"$HOME/${title}.got" & ` +
        `exec 3<>"$HOME/${title}.told"; while read -r line <&3; do eval "$line"; done`,
      () => tell("kill $!; wait; exit"),
      later,
    );
    return new Program(web.folder, title, session);
  }

  /** Has its shell run `command`, which is one line. */
  async runs(command: string): Promise<void> {
    await appendFile(join(this.folder, `${this.title}.told`), `${command}\n`);
  }

  /** Has it write `output` to its terminal. */
  async writes(output: string): Promise<void> {
    this.written += 1;
    const file = `${this.title}.${this.written}`;
    await writeFile(join(this.folder, file), output);
    await this.runs(`cat "$HOME/${file}"`);
  }

  /** Has it write the size of its terminal at the cursor: `SIZE <rows> <columns>`. */
  async writesSize(): Promise<void> {
    await this.runs(`printf 'SIZE %s' "$(stty size)"`);
  }

  /** What was typed into it so far. */
  async got(): Promise<string> {
    return (await contents(join(this.folder, `${this.title}.got`))) ?? "";
  }

  /** Waits until exactly `all` was typed into it, and never anything else than its beginning. */
  async gets(all: string): Promise<void> {
    await waitFor(`${this.title} to get ${JSON.stringify(all)}`, async () => {
      const got = await this.got();
      expect(all.startsWith(got), `${this.title} got ${JSON.stringify(got)}`).toBe(true);
      return got === all ? true : undefined;
    });
  }
}
