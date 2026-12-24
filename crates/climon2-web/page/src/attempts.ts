// The page's way back to its web monitor (resolution #1015, items 14 to 20;
// WLOSS-06 to WLOSS-09 of the web monitor acceptance documents): it keeps
// one connection, and when that is over it tries again until it has another,
// without end. When each attempt is made is decided in schedule.ts.
//
// There is one attempt at a time, or one connection, and never both. What
// asks for an attempt while one is under way has that one abandoned first.
// Only a connection that is over is followed by an attempt: one that may
// have died unnoticed is asked for a sign of life, which ends it if it gives
// none. What an abandoned socket still says is heard by nobody (signin.ts).
//
// What is still to come joins here. What the page does for each close code
// (#1387) is decided where `ended` is given one: a page that is not to try
// again is `stopped`, and Reconnect is `starts` with the attempt it had. A
// web view that is closed because there are too many (#1383), or because
// there is no memory for it (#1384), is there already: it rests until its
// user asks.
import type { Live } from "./connection";
import { DISPLACED, NO_ROOM } from "./loss";
import { LOOK, STUCK, type Schedule, UNANSWERED, slept } from "./schedule";

/** What becomes of one attempt. */
export type Progress = {
  /** The web monitor accepted the socket. */
  opened(): void;
  /** The page signed in, and the web monitor told it something: it is connected, by `live`. */
  connected(live: Live): void;
  /** The attempt or its connection is over, and the page tries again unless `code` says not to. `code` is its close code, if it has one. */
  ended(code?: number): void;
  /** It is over, and the page does not try again by itself. */
  stopped(): void;
};

/** Makes one attempt, which tells `progress` what becomes of it. Returns what abandons it: it says nothing from then on. */
export type Attempt = (progress: Progress) => () => void;

/** What the page says of its attempts while it is not connected. */
export type Trying = {
  /** Whether an attempt is under way. If not, the page waits for the next one. */
  now: boolean;
  /** Whether it has failed for so long, with the network up, that the page says more. */
  stuck: boolean;
};

/** What the attempts ask of the page. */
export type Around = {
  /** The page is seen again, or slept, or its network is back. It is said before anything is done about it. */
  woke(): void;
  /** Shows how it stands with the attempts. */
  shows(trying: Trying): void;
  /** An attempt or a connection ended with `code`, if with any. */
  ended(code: number | undefined): void;
  /** Whether the browser says that the network is up. */
  online(): boolean;
  /** Whether the page can be seen. */
  visible(): boolean;
  /** Reads the page's clock, in ms. */
  now(): number;
};

/** One thing that is to happen later. */
class Timer {
  private set: ReturnType<typeof setTimeout> | undefined;

  /** Whether it is still to happen. */
  get runs(): boolean {
    return this.set !== undefined;
  }

  /** Has `due` happen after `millis`, and nothing that was to happen before. */
  begins(millis: number, due: () => void): void {
    this.stops();
    this.set = setTimeout(() => {
      this.set = undefined;
      due();
    }, millis);
  }

  stops(): void {
    clearTimeout(this.set);
    this.set = undefined;
  }
}

/** How it stands: at rest, closed until its user asks, waiting for the next attempt, with one under way, or connected. */
type State =
  | { at: "rest" | "closed" | "waiting" }
  | { at: "trying"; abandon: () => void }
  | { at: "connected"; abandon: () => void; live: Live };

export class Attempts {
  private state: State = { at: "rest" };
  /** Makes each attempt. It is there from the first `starts` on. */
  private attempt!: Attempt;
  private stuck = false;
  /** The next attempt, or the end of what the one under way may take. */
  private readonly due = new Timer();
  /** The time after which the page counts as stuck. */
  private readonly failing = new Timer();
  /** The next look at whether the page slept. */
  private readonly look = new Timer();

  constructor(
    private readonly around: Around,
    private readonly schedule: Schedule,
  ) {}

  /**
   * The page is to be connected from now on, by `attempt`, which is made at
   * once. It is no attempt to connect again: the first of those, whenever
   * it comes, is made at once too.
   */
  starts(attempt: Attempt): void {
    this.abandons();
    this.attempt = attempt;
    this.schedule.again();
    this.tries();
    this.looks();
  }

  /** The page is not to be connected any more. */
  stops(): void {
    this.abandons();
    this.state = { at: "rest" };
    this.stuck = false;
    this.due.stops();
    this.failing.stops();
    this.look.stops();
  }

  /**
   * The page can be seen again, or it slept. A connection that reads as
   * open may be dead, and is asked. Without one there is an attempt at
   * once. Either way the delays start again. The page hears of it first:
   * what it keeps no longer is gone before anything else happens.
   */
  wakes(): void {
    this.around.woke();
    const { state } = this;
    if (state.at === "rest" || state.at === "closed") {
      return;
    }
    this.looks();
    if (state.at === "connected") {
      this.schedule.again();
      state.live.checks();
    } else {
      this.again();
    }
  }

  /** The browser says that the network is up again. */
  up(): void {
    if (this.lost) {
      this.fails();
    }
    this.wakes();
  }

  /** The browser says that the network is down: that is why the attempts fail, for as long as it is. */
  down(): void {
    this.failing.stops();
    this.stuck = false;
    this.shows();
  }

  /** The user asks for an attempt, also where the page makes none by itself. One that is under way goes on. */
  retries(): void {
    if (this.state.at === "waiting") {
      this.again();
    } else if (this.state.at === "closed") {
      this.starts(this.attempt);
    }
  }

  /** Whether the page is to be connected and is not. */
  private get lost(): boolean {
    return this.state.at === "waiting" || this.state.at === "trying";
  }

  private shows(): void {
    if (this.lost) {
      this.around.shows({ now: this.state.at === "trying", stuck: this.stuck });
    }
  }

  /** The delays start again, with an attempt at once. */
  private again(): void {
    this.abandons();
    this.schedule.again();
    this.goes();
  }

  /** Makes the next attempt, or waits for it. */
  private goes(): void {
    this.state = { at: "waiting" };
    const delay = this.schedule.next();
    if (delay === 0) {
      this.tries();
    } else {
      this.due.begins(delay, () => this.tries());
      this.shows();
    }
  }

  private tries(): void {
    this.answers();
    const abandon = this.attempt({
      opened: () => this.answers(),
      connected: (live) => this.connected(abandon, live),
      ended: (code) => this.ended(code),
      stopped: () => this.stops(),
    });
    this.state = { at: "trying", abandon };
    this.shows();
  }

  /** The web monitor has its time to answer the attempt under way, from now on. */
  private answers(): void {
    this.due.begins(UNANSWERED, () => {
      this.abandons();
      this.ended(undefined);
    });
  }

  private connected(abandon: () => void, live: Live): void {
    this.due.stops();
    this.failing.stops();
    this.stuck = false;
    this.schedule.connected();
    this.state = { at: "connected", abandon, live };
  }

  private ended(code: number | undefined): void {
    this.around.ended(code);
    if (code === DISPLACED || code === NO_ROOM) {
      this.stops();
      this.state = { at: "closed" };
      this.around.shows({ now: false, stuck: false });
      return;
    }
    this.fails();
    this.goes();
  }

  /** The attempts fail from now on, if they did not before, and the network is up. */
  private fails(): void {
    if (this.around.online() && !(this.stuck || this.failing.runs)) {
      this.failing.begins(STUCK, () => {
        this.stuck = true;
        this.shows();
      });
    }
  }

  private abandons(): void {
    if ("abandon" in this.state) {
      this.state.abandon();
    }
  }

  /** Looks now and then whether the page slept. A page that nobody sees has its timers slowed, and is woken when it is seen. */
  private looks(): void {
    const { now, visible } = this.around;
    const from = now();
    this.look.begins(LOOK, () => {
      if (visible() && slept(now() - from)) {
        this.wakes();
      } else {
        this.looks();
      }
    });
  }
}
