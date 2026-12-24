// The pairing of another browser that this paired browser started (WSIGN-04,
// WSIGN-08; resolution #236, items 5 and 7; resolution #1015, items 31 to
// 34; web view protocol, `pairing`): what its dialog shows, from the pairing
// code to the check number of the browser that entered it. The web monitor
// tells how the pairing stands, to every web view of this browser and to no
// other's. The page counts down the time that the code has left, on a clock
// it is given, and decides nothing else of the pairing.
//
// Approve admits a browser, so a press of it counts only when it began
// after that browser's check number was shown: a press that was on its way
// while the dialog changed approves nobody.
import type { Invited } from "./messages";
import { named } from "./paired";

/** `text` in groups of `size` characters, with a space between two. */
export function grouped(text: string, size: number): string {
  const groups: string[] = [];
  for (let at = 0; at < text.length; at += size) {
    groups.push(text.slice(at, at + size));
  }
  return groups.join(" ");
}

/** What the dialog says of a code that has `millis` left: a part of a second counts as a whole one. */
export function left(millis: number): string {
  if (millis <= 0) {
    return "This code no longer works.";
  }
  const seconds = Math.ceil(millis / 1000);
  const rest = `${seconds % 60}`.padStart(2, "0");
  return `It works for ${Math.floor(seconds / 60)}:${rest} more.`;
}

/** What the dialog shows. */
export type Shown =
  /** The code as two groups of four, the address it is for, and the time it has left. */
  | { at: "code"; address: string; code: string; left: string }
  /** The check number as two groups of three, the address the new browser used, and the name it gave itself. */
  | { at: "check"; address: string; number: string; suggested: string };

/** Whether `now` shows the check number that `before` showed: the browser that waits is the same one. */
function same(before: Invited | null, now: Invited | null): boolean {
  return (
    before?.state === "check" && now?.state === "check" && before.check_number === now.check_number
  );
}

export class Admitting {
  private invited: Invited | null = null;
  /** When the code ends, in ms of the page's clock. */
  private ends = 0;
  /** Whether a press began on the check number that is shown now. */
  private began = false;

  /** `now` reads the page's clock, in ms. */
  constructor(private readonly now: () => number) {}

  /** The web monitor told how the pairing stands: `invited`, or null when none is under way. */
  tells(invited: Invited | null): void {
    const before = this.invited;
    this.invited = invited;
    if (invited?.state === "code") {
      this.ends = this.now() + invited.expires_ms;
    }
    this.began = this.began && same(before, invited);
  }

  /** What the dialog shows now, if a pairing is under way. */
  get shown(): Shown | undefined {
    const { invited } = this;
    if (invited === null) {
      return undefined;
    }
    const { address } = invited;
    if (invited.state === "code") {
      return { at: "code", address, code: grouped(invited.code, 4), left: left(this.ends - this.now()) };
    }
    const number = grouped(invited.check_number, 3);
    return { at: "check", address, number, suggested: named(invited.suggested_name) };
  }

  /** What a screen reader is told when the pairing changes. */
  get said(): string {
    const { shown } = this;
    if (shown?.at === "check") {
      return `A browser entered the code at ${shown.address}. Its check number is ${shown.number}.`;
    }
    return shown ? "Waiting for a browser to enter the code." : "";
  }

  /** A press of the mouse, a finger or a key began on the dialog as it is now. */
  pressed(): void {
    this.began = this.invited?.state === "check";
  }

  /** Whether a press of Approve counts: a browser waits, and the press began after its check number was shown. */
  approves(): boolean {
    return this.began;
  }
}
