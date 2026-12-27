// A program in a session of the test's climon2 home that does what the test
// says: it writes what the test gives it, byte for byte, and keeps all that
// is typed into it. Each thing it is told waits for the one before it, and
// for nothing else.
//
// What it is told is a line of its own: `writes` and a number, `size` or
// `ends`. It is a few lines of bash. On Windows no shell reads and writes a
// terminal's bytes, and the test tool `climon2-page-session` takes the same
// lines there.
import { execFile } from "node:child_process";
import { appendFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "@playwright/test";
import type { Used } from "./blanket";
import { WINDOWS, named } from "./machine";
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
    const lines = join(web.folder, `${title}.told`);
    const ends = () => appendFile(lines, "ends\n");
    if (WINDOWS) {
      await writeFile(lines, "");
      const tool = [named("CLIMON2_PAGE_SESSION")];
      const session = await web.starts(tool, ends, later, { CLIMON2_TEST_SESSION_PROGRAM: title });
      return new Program(web.folder, title, session);
    }
    await promisify(execFile)("mkfifo", [lines]);
    // Its shell holds the pipe open, so nothing told is lost between two reads.
    const session = await web.session(
      `writes() { cat "$HOME/${title}.$1"; }; size() { printf 'SIZE %s' "$(stty size)"; }; ` +
        `ends() { kill $!; wait; exit; }; ` +
        `printf '\\033]2;${title}\\007'; stty raw -echo; cat </dev/tty >"$HOME/${title}.got" & ` +
        `exec 3<>"$HOME/${title}.told"; while read -r line <&3; do eval "$line"; done`,
      ends,
      later,
    );
    return new Program(web.folder, title, session);
  }

  /** Has its shell run `command`, which is one line. On Windows it has no shell, and does only what is said above. */
  async runs(command: string): Promise<void> {
    await appendFile(join(this.folder, `${this.title}.told`), `${command}\n`);
  }

  /** Has it write `output` to its terminal. */
  async writes(output: string): Promise<void> {
    this.written += 1;
    await writeFile(join(this.folder, `${this.title}.${this.written}`), output);
    await this.runs(`writes ${this.written}`);
  }

  /** Has it write the size of its terminal at the cursor: `SIZE <rows> <columns>`. */
  async writesSize(): Promise<void> {
    await this.runs("size");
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
