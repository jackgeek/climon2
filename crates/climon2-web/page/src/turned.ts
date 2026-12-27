// The on-screen keyboard of an iPhone whose phone has been turned (#2545).
// iOS 27.3 then no longer tells a web app of the Home Screen how much of the
// page the keyboard covers (https://bugs.webkit.org/show_bug.cgi?id=259902).
// It counts only the bar above the keyboard, and at times still counts a
// keyboard that is gone. That outlives a reload of the page, so a page cannot
// know whether the phone was turned before it. It is right again once the user
// leaves the app and comes back. Nothing that a page can do makes it right, so what the keyboard
// covers is remembered here from when iOS counted it, or else estimated.
import { type Uncovered, type Viewport, uncovered } from "./uncovered";

/** The most that the bar above the keyboard covers by itself. iOS 27.3 has it 68 high. */
const BAR = 100;

/** What the keyboard and its bar cover where iOS never counted them, on an upright phone and on one on its side: a little more than on an iPhone 17, since a gap does less harm than a covered key row. */
const UPRIGHT = 385;
const SIDEWAYS = 255;

/** The keys that an iPhone's on-screen keyboard does not have. */
const ELSEWHERE = /^(Alt|Arrow|Control|End|Escape|Home|Meta|Page|Tab)/;

/** The page as it is laid out, in CSS pixels, and whether the keyboard focus is in something that takes text. */
export type Laid = { whole: number; wide: number; typing: boolean };

export class Turned {
  /** The user types on a keyboard that is not on the screen, above which there is the bar alone. */
  private attached = false;
  /** What was covered while the user could type, and of a page of which height, until nothing is. */
  private covers: { by: number; whole: number } | undefined;
  /** What the keyboard covered last, for each height of the page. */
  private readonly covered = new Map<number, number>();

  /** The user turned the phone. What the browser says while it turns is of neither side. */
  turns(): void {
    this.covers = undefined;
  }

  /** The user pressed `key`, whose name is the browser's. Whether that shows for the first time that their keyboard is not on the screen. */
  pressed(key: string): boolean {
    const shows = !this.attached && ELSEWHERE.test(key);
    this.attached ||= shows;
    return shows;
  }

  /** What a keyboard leaves of a page that is `laid` out so, or nothing where there is none. */
  leaves(viewport: Viewport, { whole, wide, typing }: Laid): Uncovered | undefined {
    const above = uncovered(viewport, whole);
    if (!above) {
      this.closed();
      return undefined;
    }
    if (viewport.scale > 1) {
      return above;
    }
    // No keyboard is up where nothing takes text.
    if (!typing) {
      return undefined;
    }
    this.covers = { by: whole - above.height, whole };
    return this.counts(this.covers.by) ? above : { ...above, height: whole - this.hidden(whole, wide) };
  }

  /** Whether what iOS says is covered, `by`, is all that is: the whole keyboard, or the bar alone. */
  private counts(by: number): boolean {
    if (by > BAR) {
      this.attached = false;
      return true;
    }
    return this.attached;
  }

  /** What the keyboard covers of a page of this size, as iOS counted it last or else estimated. */
  private hidden(whole: number, wide: number): number {
    return this.covered.get(whole) ?? (whole > wide ? UPRIGHT : SIDEWAYS);
  }

  /** Nothing is covered any longer: what was covered last is what the keyboard covers. */
  private closed(): void {
    if (this.covers && this.covers.by > BAR) {
      this.covered.set(this.covers.whole, this.covers.by);
    }
    this.covers = undefined;
  }
}

/** Whether the page is a web app of an iPhone's Home Screen, which `standalone` and the `screen` say: of Safari's own. */
export function onHomeScreen(standalone: boolean | undefined, { width, height }: Pick<Screen, "width" | "height">): boolean {
  return standalone === true && Math.min(width, height) < 500;
}
