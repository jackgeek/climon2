// What is around the view (view.ts): what it asks of the rest of the page, and
// what the web monitor told that it shows. Types only.
import type { Annotating } from "./annotating";
import type { Choices } from "./choices";
import type { Around as Composing } from "./compose-panel";
import type { Around as Copying } from "./copy-panel";
import type { Marked } from "./marked";
import type { Bindings, Relay } from "./messages";
import type { Change } from "./rebinding";
import type { Known } from "./vacant";

/** What the view asks of the rest of the page. */
export type Page = Composing & Copying & {
  /** The IDs of the commands that the user ran from the palette, the latest first. */
  recent: string[];
  /** Whether what the user just did is thrown away, for the connection is lost. The user is told so. */
  thrown(): boolean;
  /** The user chose `session`. Whether the web monitor is asked for it. */
  choose(session: string): boolean;
  /** The user runs Copy session clipboard on `session`: the browser's write of its copy begins before this returns. */
  copies(session: string | null): void;
  /** Whether the browser has a function that writes the device's clipboard. */
  writes(): boolean;
  /** What is selected in the session's terminal. */
  marked(): Pick<Marked, "any" | "text" | "clear">;
  /** The user runs Copy selection: the browser's write of `text` begins before this returns. Whether it ended well. */
  gives(text: string): Promise<boolean>;
  /** The user asked for the attention jump: the request's number. */
  jump(): number;
  /** The user asked for control of `session` on its take control screen: the request's number. */
  take(session: string): number;
  /** The user came back to `session` from browsing the sessions. */
  acknowledge(session: string): void;
  /** The user confirmed the Delete of `session`, which was offered as `offer`: the request's number. */
  remove(session: string, offer: string): number;
  /** What of a session's annotations the user edits. It outlives this view. */
  annotating: Annotating;
  /** The user changes the keys of the commands: the request's number. */
  rebinds(this: void, change: Change): number;
  /** The user asks for a pairing with a relay or a change to one, as a request of `type` with `fields`: its number. */
  links(this: void, type: string, fields: Record<string, string | null>): number;
  /** The user closed the dialog of a pairing of another browser, which cancels the pairing. */
  unpair(): void;
  /** Tells the user `text`, over the session. */
  says(this: void, text: string): void;
  /** Tells the user none of `texts` any more. */
  unsays(this: void, texts: string[]): void;
  /** Has a screen reader say `text`, which is not shown. */
  announces(text: string): void;
  /** Sends the session `keys`, as if they were typed. */
  types(keys: string): void;
  /** Gives the session Ctrl+Break. */
  breaks(): void;
  /** Has the document and then the session's terminal hear `press`, which the page made. Whether nothing took it. */
  presses(press: KeyboardEvent): boolean;
  /** Has the session's terminal hear a copy of `press`, which a keyboard made elsewhere on the page. Whether nothing took it. */
  passes(press: KeyboardEvent): boolean;
  /** Gives the session the keyboard. */
  focus(): void;
  /** What covers the session, or where the keyboard is, may have changed. */
  presents(): void;
  /** The session's text is `pixels` large now. */
  sizes(pixels: number): void;
  /** What a screen reader is given of the session may have changed, its contrast, whether the bell is on, or whether a prefix `waits` for its key. */
  exposes(now: Choices["now"], told: Told, waits: boolean): void;
  /** The user holds an edge that changes the session's room, or let go of it. */
  holds(held: boolean): void;
};

/** What the web monitor told that the view shows. */
export type Told = Known & {
  /** Whether the user is scrolled back in the session's history. */
  back: boolean;
  /** Whether the connection is lost: then this is the last that was told, and nothing is asked. */
  lost: boolean;
  /** Whether a pairing of another browser that this browser started is under way: its dialog is open then. */
  pairing: boolean;
  /** How many connected sessions need attention. */
  attention: number;
  /** The relays that the monitor remembers, and whether changes to them are not followed. */
  relays: Relay[];
  unfollowed: boolean;
  /** The keys of the commands. */
  bindings: Bindings | undefined;
  /** Why each command that cannot run now for the selected session cannot, by its ID. */
  unavailable: ReadonlyMap<string, string>;
};
