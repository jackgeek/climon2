// What is kept of the web monitor of a test that failed, in the test's
// output folder, beside the trace: what it had printed, and the connections
// that its port had when the test failed. A request that was never answered
// shows there which side was waiting (#2166). And how each page stood: whether
// the browser still draws it, what its clock and its terminal wait for, and
// what of the session came to it and was drawn (#2314, #2452).
//
// Nothing secret is kept. A connection is addresses, a state, numbers of
// bytes and the names of programs. What was printed goes through the blanket
// check of secrets and session text first, and is left out when that finds
// anything or cannot be made.
import { readFile, readdir, readlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Browser, TestInfo } from "@playwright/test";
import { type Used, leaked } from "./blanket";
import type { Exchanges } from "./exchanged";
import { type Standing, standing } from "./standing";
import { WINDOWS } from "./machine";
import type { WebMonitor } from "./web-monitor";

/** The file that is kept, in the test's output folder. */
export const KEPT = "web-monitor.txt";

/** One end of a connection, or a listener, as the kernel has it. */
export interface End {
  near: string;
  far: string;
  state: string;
  /** Bytes that came and that no program has read. Of a listener: connections that it has not accepted. */
  unread: number;
  /** Bytes that were sent and that the other end has not taken. */
  unsent: number;
  /** The programs that hold it, each with its process ID. */
  holders: string[];
}

/** The states of the kernel's table, from 1 on. */
const STATES = [
  "ESTABLISHED",
  "SYN_SENT",
  "SYN_RECV",
  "FIN_WAIT1",
  "FIN_WAIT2",
  "TIME_WAIT",
  "CLOSE",
  "CLOSE_WAIT",
  "LAST_ACK",
  "LISTEN",
  "CLOSING",
  "NEW_SYN_RECV",
];

/** The port of `address`, which is written as the kernel's table has it. */
function port(address: string): number {
  return Number.parseInt(address.split(":")[1], 16);
}

/** `address` of the kernel's table, whose words of four bytes are in this machine's order, as people write it. */
function written(address: string): string {
  const words = address.split(":")[0].match(/.{8}/g) ?? [];
  const bytes = words.flatMap((word) => [...Buffer.from(word, "hex")].reverse());
  if (bytes.length === 4) {
    return `${bytes.join(".")}:${port(address)}`;
  }
  const groups = Array.from({ length: 8 }, (_, at) => (bytes[2 * at] * 256 + bytes[2 * at + 1]).toString(16));
  // The URL parser shortens it.
  return `${new URL(`http://[${groups.join(":")}]/`).hostname}:${port(address)}`;
}

/** What `read` gives, or nothing for a process that ended meanwhile or is not this user's. */
async function ofProcess<T>(read: Promise<T>): Promise<T | undefined> {
  try {
    return await read;
  } catch (error) {
    if (["ENOENT", "ESRCH", "EACCES", "EPERM"].includes((error as NodeJS.ErrnoException).code ?? "")) {
      return undefined;
    }
    throw error;
  }
}

/** The programs that hold each socket of `inodes`, each socket by its number. */
async function holders(inodes: ReadonlySet<string>): Promise<Map<string, string[]>> {
  const found = new Map<string, string[]>();
  for (const id of (await readdir("/proc")).filter((name) => /^\d+$/.test(name))) {
    const open = (await ofProcess(readdir(`/proc/${id}/fd`))) ?? [];
    const links = await Promise.all(open.map((fd) => ofProcess(readlink(`/proc/${id}/fd/${fd}`))));
    const sockets = new Set(links.map((link) => link?.match(/^socket:\[(\d+)\]$/)?.[1]));
    for (const inode of sockets) {
      if (inode && inodes.has(inode)) {
        const name = (await ofProcess(readFile(`/proc/${id}/comm`, "utf8"))) ?? "ended";
        found.set(inode, [...(found.get(inode) ?? []), `${name.trim()} (process ${id})`]);
      }
    }
  }
  return found;
}

/** Every listener and every end of a connection at `at`, a port of this machine. */
export async function connections(at: number): Promise<End[]> {
  const tables = await Promise.all(["tcp", "tcp6"].map((name) => readFile(`/proc/net/${name}`, "utf8")));
  const rows = tables
    .flatMap((table) => table.trim().split("\n").slice(1))
    .map((row) => row.trim().split(/\s+/))
    .filter(([, near, far]) => [near, far].some((address) => port(address) === at));
  // A socket that no program holds has the number 0.
  const held = await holders(new Set(rows.map((row) => row[9]).filter((inode) => inode !== "0")));
  return rows.map(([, near, far, state, queues, , , , , inode]) => {
    const [unsent, unread] = queues.split(":").map((bytes) => Number.parseInt(bytes, 16));
    const nobody = inode === "0" ? "no program" : "a program that cannot be read";
    return {
      near: written(near),
      far: written(far),
      state: STATES[Number.parseInt(state, 16) - 1] ?? state,
      unread,
      unsent,
      holders: held.get(inode) ?? [nobody],
    };
  });
}

/** What `web` had printed, or why that is left out. */
async function printed(web: WebMonitor, used: Used): Promise<string> {
  const file = join(web.folder, "kept-printed");
  await writeFile(file, web.printed());
  try {
    const fault = await leaked(web, used, [["the web monitor's terminal output", file]]);
    return fault === undefined ? web.printed() : `(left out: ${fault})\n`;
  } catch (error) {
    return `(left out, as it could not be checked for secrets: ${(error as Error).message})\n`;
  }
}

/** `lines`, set under the page that they are of. */
function told(lines: string[] = []): string[] {
  return lines.map((line) => `  ${line}`);
}

/**
 * Keeps what `web` had printed, the connections of its port, how the pages of
 * `browser` stand and what they `exchanged` with it, for the test of `info`,
 * which failed.
 */
export async function keep(
  web: WebMonitor,
  browser: Browser,
  exchanged: Exchanges,
  used: Used,
  info: TestInfo,
): Promise<void> {
  const pages = browser.contexts().flatMap((context) => context.pages());
  // They are read from Linux's own tables.
  const ends = (WINDOWS ? [] : await connections(web.port)).map(
    ({ near, far, state, unread, unsent, holders }) =>
      `${near} from ${far} ${state}, unread ${unread}, unsent ${unsent}, held by ${holders.join(" and ")}`,
  );
  const words = await printed(web, used);
  const said = pages.map((page) => exchanged.of(page));
  const text = (drawn: string[], stood: Standing[]) => [
    `The web monitor, process ${web.pid}, ${web.runs() ? "ran" : "had ended"} when this was written, after the test failed.`,
    "",
    `Each end of each connection at its port ${web.port}:`,
    "",
    ...(ends.length > 0 ? ends : [WINDOWS ? "not read on Windows" : "none"]),
    "",
    "An ESTABLISHED end at that port that no program holds was not accepted yet.",
    "The unread of a LISTEN is how many connections it has not accepted.",
    "",
    "Whether the browser still draws each page, in the order they were opened:",
    "",
    ...(drawn.length > 0 ? drawn : ["no page"]),
    "",
    "How each page stood, and what it and the web monitor had sent each other:",
    "",
    ...(pages.length > 0 ? pages.flatMap((_, at) => [`page ${at + 1}`, ...told(stood[at]?.lines), ...told(said[at])]) : ["no page"]),
    "",
    "What it had printed:",
    "",
    words,
  ].join("\n");
  const path = info.outputPath(KEPT);
  // A browser that draws no page at all never answers, and the rest is kept all the same.
  await writeFile(path, text(["the browser has not said"], []));
  info.attachments.push({ name: "web monitor", contentType: "text/plain", path });
  const stood = await standing(browser, pages);
  const drawn = stood?.map(({ drawn }, at) => `page ${at + 1}: ${drawn}`) ?? ["the browser cannot be asked"];
  await writeFile(path, text(drawn, stood ?? []));
}
