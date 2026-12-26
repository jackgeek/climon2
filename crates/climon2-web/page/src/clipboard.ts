// The command Copy session clipboard on one connection (resolution #1263,
// items 14, 16, 27 and 28; ADR 0023; web view protocol, `clipboard_pull`,
// `part` and `part_ack`). It is the one thing that has the page write a
// session's clipboard copy to the device's clipboard, and the one thing that
// asks the web monitor for a copy: no toast, no message and no other command
// does either. The page's other write of text that a session has is of what
// the user sees and copies themselves (`gives`, and the copy panel).
//
// The browser's write begins in the turn in which the user runs the command,
// with the text as a promise. The promise is kept when the web monitor says
// that the whole copy came, and broken when it says anything else, when the
// connection is lost and when a later run takes its place. So the device's
// clipboard is given the whole copy or nothing.
//
// The page holds the parts of a copy only until its `result`, and the whole
// copy only in the promise that the browser reads. It shows a copy nowhere,
// and what it tells the user is fixed words or the web monitor's reason. A
// copy that the browser refuses is dropped: running the command again
// fetches it again.
import type { CopyPart, Result } from "./messages";

/** What the user is told once the browser has the copy. */
const WRITTEN = "Copied to this device's clipboard";
/** What they are told when the browser does not take a write. It says nothing of the copy. */
const REFUSED = "The browser did not allow the copy";
const FETCHING = "Fetching the copy…";
const NOT_ARRIVED = "The copy did not arrive";
/** How long a fetch goes on before the user is told of it, in ms. */
const SOON = 1000;

/** What they are told of an ending for which the web monitor has no words, by its code. */
const ENDINGS = new Map([
  ["gone", "This session is no longer listed"],
  ["abandoned", "Another web view fetched a copy: nothing was copied here"],
]);

/** What the user is told of a fetch that gave no copy: the web monitor's words for its `error`, or the page's own. */
function reason(error: Result["error"]): string {
  return error?.text ?? ENDINGS.get(String(error?.code)) ?? NOT_ARRIVED;
}

/**
 * Begins a write of the text that `copy` comes to, and of nothing if it
 * never does, to the device's clipboard. It ends as the browser's write
 * does: kept once the clipboard has the text, broken when the browser
 * refuses.
 */
export type Write = (copy: Promise<string>) => Promise<void>;

/**
 * Gives the browser `text` to `write`, which the user copies by the command
 * Copy selection, and `says` to them how that ended. Whether the clipboard
 * has it. A text with nothing in it is not written.
 */
export async function gives(text: string, write: Write | undefined, says: (text: string) => void): Promise<boolean> {
  if (text === "" || !write) {
    return false;
  }
  try {
    await write(Promise.resolve(text));
  } catch {
    says(REFUSED);
    return false;
  }
  says(`Copied ${text.length} characters`);
  return true;
}

/** What the command asks of its connection and of the page. */
export type Asks = {
  /** Sends a request, and returns its number. */
  make(type: string, fields: object): number;
  send(message: string): void;
  /** Tells the user `text`. */
  says(text: string): void;
};

/**
 * One run of the command. Its copy is fetched while it has `parts`. It has
 * none once the browser refused its write, so that what still comes is
 * dropped, and none once it is over. In between, the whole copy `arrived`
 * and is the browser's to write.
 */
type Run = {
  /** The number of its request. */
  id: number;
  /** The parts of its copy that came, while the copy is fetched and wanted. */
  parts: string[] | undefined;
  /** Whether the browser's write was given the whole copy. */
  arrived: boolean;
  /** Tells the user that it is still fetched. */
  timer: ReturnType<typeof setTimeout>;
  /** Gives the browser's write the whole copy, or has it end with nothing. */
  keep(whole: string): void;
  fail(why: Error): void;
};

/** `run` holds no part from now on, and takes none. What tells of its fetching is not said any more. */
function drops(run: Run): void {
  clearTimeout(run.timer);
  run.parts = undefined;
}

/**
 * The write of the browser's `clipboard`, which makes its items with `Item`.
 * None where the browser has no such function: the command cannot run there.
 */
export function writer(clipboard: Pick<Clipboard, "write"> | undefined, Item: typeof ClipboardItem | undefined): Write | undefined {
  if (typeof clipboard?.write !== "function" || typeof Item !== "function") {
    return undefined;
  }
  // The browser is asked in this turn, and one that throws refuses.
  return async (copy) =>
    clipboard.write([new Item({ "text/plain": copy.then((text) => new Blob([text], { type: "text/plain" })) })]);
}

export class Copies {
  /** The run whose request is not answered yet. */
  private run: Run | undefined;

  constructor(private readonly asks: Asks) {}

  /**
   * The user runs the command on `session`: its copy is asked for, and the
   * browser's `write` begins now. A run before it that is not answered
   * gives way, and writes nothing.
   */
  copies(session: string, write: Write): void {
    this.ends();
    const settles: Pick<Run, "keep" | "fail">[] = [];
    const copy = new Promise<string>((keep, fail) => settles.push({ keep, fail }));
    // The browser's write says how it ended. Nothing else waits for the copy.
    copy.catch(() => {});
    const run: Run = {
      id: this.asks.make("clipboard_pull", { session }),
      parts: [],
      arrived: false,
      timer: setTimeout(() => this.asks.says(FETCHING), SOON),
      ...settles[0],
    };
    this.run = run;
    write(copy).then(
      () => this.wrote(run),
      () => this.refused(run),
    );
  }

  /** A part of a copy came. One of the run under way is acknowledged, and kept while its copy is wanted. */
  came({ id, number, text, last }: CopyPart): void {
    const { run } = this;
    if (run?.id !== id) {
      return;
    }
    run.parts?.push(text);
    if (!last) {
      this.asks.send(JSON.stringify({ type: "part_ack", id, number }));
    }
  }

  /** A request was answered. The copy is whole, and used, only when the answer to its own request has no error. */
  answered({ id, error }: Result): void {
    const { run } = this;
    if (run?.id !== id) {
      return;
    }
    this.run = undefined;
    if (error || !run.parts) {
      this.fails(run, reason(error));
      return;
    }
    const whole = run.parts.join("");
    drops(run);
    run.arrived = true;
    run.keep(whole);
  }

  /** The connection is lost: the fetch ends, and nothing of it goes on. */
  loses(): void {
    this.ends(NOT_ARRIVED);
  }

  /** The run under way ends with no copy. The user is told `why`, if anything. */
  private ends(why?: string): void {
    const { run } = this;
    this.run = undefined;
    if (run) {
      this.fails(run, why);
    }
  }

  /** `run` has no copy to write. The user is told `why`, unless they were told that the browser refused. */
  private fails(run: Run, why: string | undefined): void {
    const fetching = run.parts !== undefined;
    drops(run);
    run.fail(new Error("no copy"));
    if (fetching && why !== undefined) {
      this.asks.says(why);
    }
  }

  /** The browser's write of `run` ended well: the clipboard has the copy if the browser was given it. */
  private wrote(run: Run): void {
    if (run.arrived) {
      this.asks.says(WRITTEN);
    }
  }

  /** The browser refused the write of `run`. What there is of its copy is dropped, and so is what still comes. */
  private refused(run: Run): void {
    if (run.parts || run.arrived) {
      drops(run);
      this.asks.says(REFUSED);
    }
  }
}
