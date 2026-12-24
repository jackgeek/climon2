// When the page connects again (resolution #1015, items 14 to 17 and 19;
// #1134, item 26): the numbers, and how long each attempt waits for. It is
// given the clock and the random number, sets no timer and touches nothing
// of the browser. attempts.ts acts on it.

/** How long the web monitor has to accept an attempt, and then to tell the page something, in ms. */
export const UNANSWERED = 10_000;

/** How long a connection lasts, in ms, for the delays to start again after it. */
export const STEADY = 15_000;

/** How long the page fails with the network up, in ms, before it says more of it. */
export const STUCK = 30_000;

/** How often the page looks whether its clock has jumped, in ms. */
export const LOOK = 5_000;

/** How late a look is, in ms, when the page slept and was not only busy. */
const SLEPT = 5_000;

/** The delay after the first attempt, which is made at once, in ms. Each later one is twice the one before it. */
const FIRST = 1_000;

/** The longest delay, in ms, before its spread. */
const MOST = 30_000;

/** How far a delay is from its number at most, as a part of it, so that many pages do not all come back at once. */
const SPREAD = 0.2;

/** Whether the page slept, when `passed` ms are over since it began a wait for its next look. */
export function slept(passed: number): boolean {
  return passed >= LOOK + SLEPT;
}

export class Schedule {
  /** How many attempts were made since the delays began. */
  private made = 0;
  /** When the page was connected, if it is. */
  private since: number | undefined;

  /** `now` reads the page's clock, in ms, and `random` gives a number from 0 to 1, without 1. */
  constructor(
    private readonly now: () => number,
    private readonly random: () => number,
  ) {}

  /** The delays start again: the next attempt is made at once. */
  again(): void {
    this.made = 0;
  }

  /** The page is connected. */
  connected(): void {
    this.since = this.now();
  }

  /** There is to be another attempt, for the connection or the attempt before it is over: in how many ms. */
  next(): number {
    if (this.since !== undefined && this.now() - this.since >= STEADY) {
      this.again();
    }
    this.since = undefined;
    const { made } = this;
    this.made += 1;
    const delay = made === 0 ? 0 : Math.min(FIRST * 2 ** (made - 1), MOST);
    return delay * (1 + SPREAD * (2 * this.random() - 1));
  }
}
