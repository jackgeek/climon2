// A text that travels in parts, since it may not fit one message (web view
// protocol, Parts): cut between whole characters, and sent no further than
// the web monitor acknowledged. Other messages pass between the parts.

/** The most bytes of one message (web view protocol, Framing). */
const MESSAGE_MOST = 65_536;

/** The most parts of a run that are not acknowledged. */
const UNACKNOWLEDGED_MOST = 8;

/** The bytes of `text` as UTF-8. */
export const bytes = (text: string) => new TextEncoder().encode(text).length;

/** Whether `text` may be cut at `at`: not in the middle of a character. */
const whole = (text: string, at: number) => !/[\udc00-\udfff]/.test(text.charAt(at));

/** One run of parts, for the request `id`. */
export class Run {
  /** Where in the text the next part begins, and its number. */
  private at = 0;
  private next = 0;
  /** How many parts were acknowledged. */
  private acknowledged = 0;
  /** Whether the last part is sent. */
  private over = false;

  /** A run of `text`, which holds no half character. Its first parts are sent at once. */
  constructor(
    private readonly send: (message: string) => void,
    private readonly id: number,
    private readonly text: string,
  ) {
    this.goes();
  }

  /** Whether all of the text is sent. */
  get sent(): boolean {
    return this.over;
  }

  /** The web monitor took the part `number`, and every one before it. */
  acknowledges(number: number): void {
    this.acknowledged = number + 1;
    this.goes();
  }

  private goes(): void {
    while (!this.over && this.next - this.acknowledged < UNACKNOWLEDGED_MOST) {
      this.part();
    }
  }

  /** Sends the next part, as much of the text as fits a message or half as much. */
  private part(): void {
    const { id, text, at, next: number } = this;
    let end = Math.min(at + MESSAGE_MOST, text.length);
    const message = () => {
      end -= whole(text, end) ? 0 : 1;
      const last = end === text.length;
      return JSON.stringify({ type: "part", id, number, text: text.slice(at, end), last });
    };
    let part = message();
    while (bytes(part) > MESSAGE_MOST) {
      end = at + Math.ceil((end - at) / 2);
      part = message();
    }
    this.at = end;
    this.next += 1;
    this.over = end === text.length;
    this.send(part);
  }
}
