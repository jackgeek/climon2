// The packaged web monitor, started by `c2 web` in a climon2 home of its
// own, for one page test. It is `climon2_test_term::web` for TypeScript, and
// like it knows the web monitor only by what it leaves on disk and on the
// network.
import { type ChildProcess, execFile, spawn } from "node:child_process";
import { link, mkdir, mkdtemp, readFile, readdir, rename, rm, writeFile } from "node:fs/promises";
import { type AddressInfo, createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { promisify } from "node:util";
import { expect } from "@playwright/test";
import { LAUNCHER, LOCAL, TOLD_TO_END, WINDOWS, environment, free, named } from "./machine";
import { Terminal } from "./terminal";

/**
 * How often a start is tried again when another program took the port
 * between the harness finding it free and the web monitor binding it.
 */
const TRIES = 10;

/** What the clock of a session's daemon reads, which nothing moves: 2027-01-15T08:00:00Z. */
const SESSIONS_CLOCK = 1_800_000_000_000;

/** How long to pause after each poll, in ms; the last goes on repeating. */
const PAUSES = [10, 20, 50, 100];

/**
 * Polls `find` until it gives something, and returns that. The configuration's
 * limit ends a wait that hangs.
 */
export async function waitFor<T>(what: string, find: () => Promise<T | undefined>): Promise<T> {
  let found: T | undefined;
  const look = async () => {
    found = await find();
    return found !== undefined;
  };
  await expect.poll(look, { message: `waiting for ${what}`, intervals: PAUSES }).toBe(true);
  return found as T;
}

/** What `path` holds, or nothing if there is no such file. */
export async function contents(path: string): Promise<string | undefined> {
  try {
    return await readFile(path, "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") {
      return undefined;
    }
    throw error;
  }
}

/** A port nothing listened on a moment ago. */
export async function freePort(): Promise<number> {
  const server = createServer();
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const { port } = server.address() as AddressInfo;
  await new Promise((resolve) => server.close(resolve));
  return port;
}

/** The programs that every test shares, installed in one folder. */
const shared = (): string => named("CLIMON2_PAGE_PROGRAMS");

/** The version of the second-release fixture (`climon2_fixtures::second_release`). */
const SECOND = "0.0.97";

/** The files of the second-release fixture, by the names of the installed files that they stand for. */
const FIXTURE = new Map([
  ["climon2-daemon", "climon2-second-release-daemon"],
  ["libclimon2_client.so", "deps/libclimon2_second_release.so"],
]);

/** The version that is current in the installation `programs`. */
const current = async (programs: string): Promise<string> => (await readFile(join(programs, "current"), "utf8")).trimEnd();

/** An installation like that of `shared`, for one test alone. Its files are the same: none is written. */
async function installation(): Promise<string> {
  const from = shared();
  const own = await mkdtemp(join(dirname(from), "own-"));
  const version = await current(from);
  await linked(join(from, version), join(own, version));
  await link(join(from, "c2"), join(own, "c2"));
  await writeFile(join(own, "current"), `${version}\n`);
  return own;
}

/** Makes the folder `to`, with every file of `from`, or in its place the one that `other` names. */
async function linked(from: string, to: string, other = (_: string): string | undefined => undefined): Promise<void> {
  await mkdir(to);
  for (const name of await readdir(from)) {
    await link(other(name) ?? join(from, name), join(to, name));
  }
}

/** Removes `folder`, unless a process of Windows, which ends a moment later than it says, still holds something there. */
async function removed(folder: string): Promise<true | undefined> {
  try {
    await rm(folder, { recursive: true });
    return true;
  } catch (error) {
    if (WINDOWS && ["EBUSY", "EPERM", "ENOTEMPTY"].includes((error as NodeJS.ErrnoException).code ?? "")) {
      return undefined;
    }
    throw error;
  }
}

export class WebMonitor {
  private stopped = false;
  /** Whether it is stopped for a while, by `pause`. */
  private paused = false;
  /** The terminals of its home's commands, which end when it stops. */
  private readonly terminals: Terminal[] = [];
  /** What ends each of its home's sessions, which is done when it stops. */
  private readonly endings = new Map<string, () => Promise<void>>();
  /** All that every process of it has printed so far. */
  private output = "";
  /** The launcher that the test started. */
  private process: ChildProcess;
  /** The web monitor that its state file named last. */
  private serving: number | undefined;

  private constructor(
    /** Its climon2 home. */
    readonly home: string,
    /** The test's own folder, which holds the home and is no part of it. */
    readonly folder: string,
    /** The port it listens on, on loopback. */
    readonly port: number,
    /** The public addresses it lists, each as `web.addresses` names it. */
    private readonly addresses: readonly string[],
    /** Those that its transport reports when it starts, and may withdraw. */
    private readonly reported: readonly string[],
    /** The folder of the installed programs that it and its home's commands run. */
    private readonly programs: string,
  ) {
    this.process = this.spawned();
  }

  /** All it has printed so far, on stdout and stderr. */
  readonly printed = (): string => this.output;

  /** The installed `c2`. */
  private get launcher(): string {
    return join(this.programs, LAUNCHER);
  }

  private get environment(): NodeJS.ProcessEnv {
    return environment(this.folder, this.programs);
  }

  /** A new `c2 web` for its home, whose output is added to what it printed. */
  private spawned(): ChildProcess {
    const child = spawn(this.launcher, ["web"], {
      cwd: this.folder,
      env: {
        ...this.environment,
        CLIMON2_WEB_CLOCK: clockFile(this.folder),
        CLIMON2_WEB_TRANSPORT: transportFile(this.folder),
      },
      stdio: ["ignore", "pipe", "pipe"],
      windowsHide: true,
    });
    for (const stream of [child.stdout, child.stderr]) {
      stream.setEncoding("utf8").on("data", (text: string) => {
        this.output += text;
      });
    }
    return child;
  }

  /**
   * Whether its process serves: true once its state file names it, false
   * when it ended instead. The launcher and the CLI become the web monitor,
   * so the process started here is the one the file names. On Windows they
   * wait for it, and it is another.
   */
  private serves(): Promise<boolean> {
    return waitFor("the web monitor to serve or to end", async () => {
      if (this.ended()) {
        return false;
      }
      const state = await contents(join(this.home, "web", "state.json"));
      const pid: unknown = state && JSON.parse(state).pid;
      if (typeof pid !== "number" || pid === this.serving || (!WINDOWS && pid !== this.process.pid)) {
        return undefined;
      }
      this.serving = pid;
      return true;
    });
  }

  /**
   * Starts `c2 web` on a free port, its clock stopped at its start. It
   * lists the public addresses `addresses`, each written as the
   * `web.addresses` setting has it: `https://` and a host name. Each of
   * `settings` is one more line of its `config.toml`. Its transport, which
   * only a test build has, reports the addresses `reported`. Its home has
   * shown the first-run hint already, unless `introduces` is true. With `own`
   * its programs are an installation of its own, which the test may `upgrade`.
   */
  static async start(
    addresses: readonly string[] = [],
    settings: readonly string[] = [],
    reported: readonly string[] = [],
    introduces = false,
    own = false,
  ): Promise<WebMonitor> {
    const programs = own ? await installation() : shared();
    for (let tries = 1; ; tries += 1) {
      const started = await WebMonitor.tried(await freePort(), addresses, settings, reported, introduces, programs);
      if (started instanceof WebMonitor) {
        return started;
      }
      if (!started.includes("cannot listen on") || tries === TRIES) {
        throw new Error(`c2 web did not start: ${started}`);
      }
    }
  }

  /** One start on `port`: the web monitor, or what it printed as it ended. */
  private static async tried(
    port: number,
    addresses: readonly string[],
    settings: readonly string[],
    reported: readonly string[],
    introduces: boolean,
    programs: string,
  ): Promise<WebMonitor | string> {
    const folder = await mkdtemp(join(tmpdir(), "page-"));
    const home = join(folder, "climon2");
    await mkdir(home);
    if (WINDOWS) {
      await mkdir(join(folder, LOCAL));
    }
    const listed = `web.addresses = ${JSON.stringify(addresses)}`;
    const transport = `web.transport = "${reported.length > 0 ? "mytunnel" : "none"}"`;
    const lines = [`web.port = ${port}`, listed, transport, ...settings, ""];
    await writeFile(join(home, "config.toml"), lines.join("\n"));
    if (!introduces) {
      await writeFile(join(home, "web-preferences.toml"), "version = 1\nfirst_run_hint_shown = true\n", { mode: 0o600 });
    }
    await writeFile(clockFile(folder), "0");
    await writeFile(transportFile(folder), reported.join("\n"));
    const web = new WebMonitor(home, folder, port, addresses, reported, programs);
    if (await web.serves()) {
      return web;
    }
    await waitFor("nothing to hold the test's folder", () => removed(folder));
    return web.output;
  }

  /**
   * Stops it for a while, as a user stops `c2 web`: its home and its port
   * stay its own, and `resume` starts it again there. Fails if it had
   * already ended or ends otherwise than told to.
   */
  async pause(): Promise<void> {
    await this.end();
    this.paused = true;
  }

  /**
   * Starts it again after `pause`, in the same home and on the same port.
   * Its clock goes on from where the test last moved it.
   */
  async resume(): Promise<void> {
    this.process = this.spawned();
    if (!(await this.serves())) {
      throw new Error(`c2 web did not start again: ${this.output}`);
    }
    this.paused = false;
  }

  /**
   * Installs the second-release fixture as the current version of its own
   * installation, by that release's installer. Its web monitor and its page
   * are those of the version before: only its version is another. The web
   * monitor restarts into it once its clock has it look for one.
   */
  async upgrade(): Promise<void> {
    const built = named("CLIMON2_PAGE_BUILT");
    // Beside the installation: a link reaches no other file system.
    const release = `${this.programs}-release`;
    await mkdir(release);
    await link(join(this.programs, "c2"), join(release, "c2"));
    await link(join(built, "climon2-second-release-install"), join(release, "install"));
    await linked(join(this.programs, await current(this.programs)), join(release, SECOND), (name) => {
      const fixture = FIXTURE.get(name);
      return fixture && join(built, fixture);
    });
    await promisify(execFile)(join(release, "install"), ["--dir", this.programs], { env: { HOME: release, PATH: "/usr/bin:/bin" } });
    await rm(release, { recursive: true });
  }

  /** Whether it restarted into the version that `upgrade` installed. */
  restarted(): boolean {
    return this.output.includes(`restarting into climon2 ${SECOND} for an upgrade`);
  }

  /** Its transport reports `reported` from now on, and withdraws what it reported before that is not among them. */
  async reports(reported: readonly string[]): Promise<void> {
    const file = transportFile(this.folder);
    await writeFile(`${file}.new`, reported.join("\n"));
    await rename(`${file}.new`, file);
  }

  /** Where a browser finds the page. */
  get address(): string {
    return `http://localhost:${this.port}/`;
  }

  /**
   * The names a browser has for it: each loopback host with the port, and
   * the host of each public address it lists or its transport reports.
   */
  get hosts(): string[] {
    const local = ["localhost", "127.0.0.1", "[::1]"].map((host) => `${host}:${this.port}`);
    return [...local, ...this.publicHosts];
  }

  /** The host of each public address, with its port when the address names one. */
  get publicHosts(): string[] {
    return [...this.addresses, ...this.reported].map((address) => new URL(address).host);
  }

  /**
   * Runs `c2` with `args` for its climon2 home in a terminal, as
   * `c2 web pair` is run beside it. The terminal ends when it stops.
   */
  terminal(args: string[]): Terminal {
    const terminal = Terminal.start(this.launcher, args, this.folder, this.environment);
    this.terminals.push(terminal);
    return terminal;
  }

  /**
   * Starts a session of its home that runs `script` in a shell, detached,
   * and returns its session ID. When the web monitor stops, `end` has the
   * script end: `c2 kill` would first give it the grace of a hang-up. The
   * clock of its daemon stands `later` ms after that of the others, so what
   * changes there is newer than what changes in them.
   */
  session(script: string, end: () => Promise<void>, later = 0): Promise<string> {
    return this.starts(["/bin/bash", "-c", script], end, later);
  }

  /** Starts a session as `session` does, which runs `command` with `more` in its environment. */
  async starts(
    command: string[],
    end: () => Promise<void>,
    later = 0,
    more: NodeJS.ProcessEnv = {},
  ): Promise<string> {
    const clock = join(this.folder, `sessions-clock-${later}`);
    await writeFile(clock, `${SESSIONS_CLOCK + later}`);
    const session = await this.answer(free(this.launcher, ["exec", "--detached", ...command]), {
      ...more,
      CLIMON2_DAEMON_CLOCK: clock,
    });
    this.endings.set(session, end);
    return session;
  }

  /** `session` was deleted, and its program is gone: nothing is left to end it. Returns once nothing of it is kept. */
  async deleted(session: string): Promise<void> {
    this.endings.delete(session);
    await waitFor(`${session} to be deleted`, async () => {
      const left = await readdir(join(this.home, "sessions"));
      return left.some((name) => name.includes(session)) ? undefined : true;
    });
  }

  /** Whether somebody controls the session `session`, as `c2 list` has it. */
  async controlled(session: string): Promise<boolean> {
    const listed: { session_id: string; state: { controlled: boolean } }[] = JSON.parse(await this.answer([this.launcher, ["list", "-j"]]));
    const found = listed.find(({ session_id }) => session_id === session);
    if (!found) {
      throw new Error("the session is not listed");
    }
    return found.state.controlled;
  }

  /** What `program` prints for `args` in its home, with `more` in its environment. */
  private answer([program, args]: [string, string[]], more: NodeJS.ProcessEnv = {}): Promise<string> {
    const options = { cwd: this.folder, env: { ...this.environment, ...more }, windowsHide: true };
    return new Promise((resolve, reject) => {
      execFile(program, args, options, (error, printed, said) => {
        if (error) {
          reject(new Error(`${program} ${args[0]} failed: ${error.message} ${said}`));
        } else {
          resolve(printed.trim());
        }
      });
    });
  }

  /** What its file of paired browsers holds: each browser as the file has it. */
  async paired(): Promise<Record<string, unknown>[]> {
    const file = await contents(join(this.home, "web", "browsers.json"));
    return file === undefined ? [] : JSON.parse(file).browsers;
  }

  /** What its file of passkeys holds: each passkey as the file has it. None before the first is begun. */
  async passkeys(): Promise<Record<string, unknown>[]> {
    const file = await contents(join(this.home, "web", "passkeys.json"));
    return file === undefined ? [] : JSON.parse(file).passkeys;
  }

  /** Its process, which its state file names. */
  get pid(): number {
    return this.serving as number;
  }

  /** Whether it still runs. */
  runs(): boolean {
    return !this.ended();
  }

  /**
   * Moves its clock to `millis` past its start, and returns once it has done
   * what was due by then. On Windows its clock is the machine's.
   */
  async moveClock(millis: number): Promise<void> {
    if (WINDOWS) {
      return;
    }
    const file = clockFile(this.folder);
    await writeFile(`${file}.new`, `${millis}`);
    await rename(`${file}.new`, file);
    await waitFor(`the web monitor to end a turn at ${millis} ms`, async () => {
      if (this.ended()) {
        throw new Error(`the web monitor ended: ${this.printed()}`);
      }
      return (await contents(`${file}.ack`)) === `${millis}` ? true : undefined;
    });
  }

  /** What the log of its run holds so far. */
  async log(): Promise<string> {
    const folder = join(this.home, "logs", "general");
    const logs = (await readdir(folder)).filter((name) => name.startsWith("web-"));
    if (logs.length !== 1) {
      throw new Error(`not one web log: ${logs}`);
    }
    return readFile(join(folder, logs[0]), "utf8");
  }

  /**
   * Stops it, and fails if it had already ended or ends otherwise than told
   * to. A second call does nothing. Its folder stays until `remove`.
   */
  async stop(): Promise<void> {
    if (this.stopped) {
      return;
    }
    this.stopped = true;
    for (const terminal of this.terminals) {
      terminal.end();
    }
    if (!this.paused) {
      await this.end();
    }
    for (const end of this.endings.values()) {
      await end();
    }
    const kept = join(this.home, "sessions");
    await waitFor("the sessions to end", async () => {
      const left = this.endings.size > 0 ? await readdir(kept) : [];
      return left.some((name) => name.endsWith(".pty")) ? undefined : true;
    });
  }

  /**
   * Ends its process, and fails unless it ends as one told to does. A web
   * monitor that stops gives its pages a bounded time on its clock to answer
   * their close, and a page may be gone or stand still: the clock is moved on
   * until the process has ended.
   */
  private async end(): Promise<void> {
    if (!this.ended()) {
      process.kill(this.pid, "SIGTERM");
    }
    const file = clockFile(this.folder);
    await waitFor("the web monitor to end", async () => {
      if (this.ended()) {
        return true;
      }
      const stood = Number((await contents(file)) ?? 0);
      await writeFile(`${file}.new`, `${stood + 1000}`);
      await rename(`${file}.new`, file);
      return undefined;
    });
    const { exitCode, signalCode } = this.process;
    if (exitCode !== TOLD_TO_END) {
      throw new Error(`the web monitor ended with ${exitCode ?? signalCode}: ${this.printed()}`);
    }
  }

  /** Removes the test's folder, with the home, and an installation of its own, once it is stopped. */
  async remove(): Promise<void> {
    await waitFor("nothing to hold the test's folder", () => removed(this.folder));
    if (this.programs !== shared()) {
      await rm(this.programs, { recursive: true });
    }
  }

  private ended(): boolean {
    return this.process.exitCode !== null || this.process.signalCode !== null;
  }
}

/** The file that sets the transport of the web monitor of the test's `folder`: the addresses it reports, one on each line. */
function transportFile(folder: string): string {
  return join(folder, "web-transport");
}

/** The file its clock's test hook reads, in the test's own `folder`. */
function clockFile(folder: string): string {
  return join(folder, "web-clock");
}
