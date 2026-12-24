// The web view preferences as the page has them (web view protocol,
// `preferences` and `preference_set`). What the user chooses here holds at
// once. The web monitor hears of it, and what it says of another choice
// meanwhile does not undo it.
import type { Preferences, Result } from "./messages";

type Fields = Omit<Preferences, "type">;

export class Choices {
  /** The choices that the web monitor has not answered yet, by their requests' numbers. */
  private readonly asked = new Map<number, Partial<Fields>>();

  constructor(
    /** What the web monitor told last. */
    private told: Fields,
    /** Asks the web monitor for a change, and returns the request's number. */
    private readonly ask: (change: { name: string; value: unknown }) => number,
  ) {}

  /** Each preference as it holds now. */
  get now(): Fields {
    return Object.assign({}, this.told, ...this.asked.values());
  }

  /** The user chose `value` for `name`. Nothing is asked when it is so already. */
  choose<Name extends keyof Fields>(name: Name, value: Fields[Name]): void {
    if (this.now[name] !== value) {
      this.asked.set(this.ask({ name, value }), { [name]: value } as Partial<Fields>);
    }
  }

  /** The web monitor told `preferences`. */
  tells(preferences: Preferences): void {
    this.told = preferences;
  }

  /**
   * Another connection told `preferences`, which hold from now on. What was
   * chosen while there was none was never asked for, and what the one before
   * did not answer is as the web monitor says now.
   */
  renews(preferences: Preferences): void {
    this.asked.clear();
    this.tells(preferences);
  }

  /**
   * The web monitor answered a request. A choice holds whether or not it
   * could be saved, so what it told before is changed by it. Returns what the
   * user is to be told when it could not.
   */
  answered({ id, error }: Result): string | undefined {
    const change = this.asked.get(id);
    this.told = Object.assign({}, this.told, change);
    this.asked.delete(id);
    return change && error ? `Could not save preferences: ${error.text}` : undefined;
  }
}
