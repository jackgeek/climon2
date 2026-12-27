// What the harness does otherwise on Windows, where the Windows set runs
// against the programs of a release zip (#1441). Those have no test hooks:
// their clocks are the machine's, and no test moves them.
import { tmpdir } from "node:os";
import { join } from "node:path";

export const WINDOWS = process.platform === "win32";

/** The launcher's file name. */
export const LAUNCHER = WINDOWS ? "c2.exe" : "c2";

/**
 * The status that `c2 web` ends with once `process.kill` told its web monitor
 * to end. Windows has no signals: a process that is told so ends at once, with
 * the status 1, which `c2 web` itself never ends with.
 */
export const TOLD_TO_END = WINDOWS ? 1 : 143;

/** What `name` holds, which `cargo xtask` sets for a page test. */
export function named(name: string): string {
  const value = process.env[name];
  if (!value) {
    throw new Error(`${name} is not set: run these tests with cargo xtask page-tests, or page-smoke on Windows`);
  }
  return value;
}

/**
 * The folder of the test's that is its `LOCALAPPDATA` on Windows. A session's
 * socket is below it, and a socket's path has room for no longer a name.
 */
export const LOCAL = "l";

/** The variables that a Windows program needs to start and to find the system's files. */
const SYSTEM = [
  "SystemRoot",
  "SystemDrive",
  "windir",
  "ComSpec",
  "PATHEXT",
  "NUMBER_OF_PROCESSORS",
  "PROCESSOR_ARCHITECTURE",
  // Where the hosted runner keeps what PowerShell knows of its modules. The
  // test tool that starts a session uses PowerShell, which without it first
  // reads them all, for 20 seconds.
  "PSModuleAnalysisCachePath",
];

/** The environment of a command of the climon2 home in the test's `folder`, with the installed `programs`. */
export function environment(folder: string, programs: string): NodeJS.ProcessEnv {
  const own = { HOME: folder, CLIMON2_HOME: join(folder, "climon2"), TERM: "xterm-256color" };
  if (!WINDOWS) {
    return {
      ...own,
      CLIMON2_TEST_TMP: process.env.CLIMON2_TEST_TMP,
      TMPDIR: tmpdir(),
      PATH: `${programs}:/usr/bin:/bin`,
      LANG: "en_US.UTF-8",
      SHELL: "/bin/sh",
    };
  }
  const system = join(named("SystemRoot"), "System32");
  return {
    ...Object.fromEntries(SYSTEM.map((name) => [name, process.env[name]])),
    ...own,
    PATH: [programs, system, named("SystemRoot"), join(system, "WindowsPowerShell", "v1.0")].join(";"),
    USERPROFILE: folder,
    TEMP: folder,
    TMP: folder,
    LOCALAPPDATA: join(folder, LOCAL),
    CLIMON2_TEST_CONPTY_CACHE: named("CLIMON2_TEST_CONPTY_CACHE"),
  };
}

/**
 * The command line that starts a session's daemon by running `program` with
 * `args`. The daemon must leave the job that it is started in, and the job of
 * a hosted Windows runner lets nothing out, so there a test tool runs the
 * command outside every job.
 */
export function free(program: string, args: string[]): [program: string, args: string[]] {
  return WINDOWS ? [named("CLIMON2_PAGE_SESSION"), ["outside", program, ...args]] : [program, args];
}
