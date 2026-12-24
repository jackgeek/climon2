// The wide layout: what of it shows, and what each command does to it
// (resolutions #916, #1137 and #1139; WUI-02 of the web monitor acceptance
// documents). Its choices are web view preferences, which every web view
// shares. Whether the large sessions list is open is this page's alone.
import type { Choices } from "./choices";
import type { Preferences } from "./messages";

/** The least width of the expanded sidebar, in CSS pixels, as all here are. */
export const SIDEBAR_LEAST = 160;
/** What the sidebar leaves of the page, where there is that much. */
export const SESSION_LEAST = 320;
/** How far one key press moves the sidebar's edge. */
export const STEP = 16;

export type Sidebar = Preferences["sidebar"];

/** A place that can have the keyboard. */
export type Place = "session" | "sidebar";

/** The width of a sidebar that is to be `width` wide, on a page `room` wide. */
function fitted(width: number, room: number): number {
  return Math.max(SIDEBAR_LEAST, Math.min(Math.round(width), room - SESSION_LEAST));
}

export class Layout {
  /** Where the keyboard was when the large list opened, while it is open. */
  private listFrom: Place | undefined;
  /** What the sidebar is, or was before it was closed. */
  private open: Exclude<Sidebar, "closed"> = "expanded";
  /** The width to which the user has dragged the sidebar, until they let go. */
  private dragged: number | undefined;

  constructor(private readonly choices: Choices) {
    this.told();
  }

  /** The web monitor told the preferences. */
  told(): void {
    this.remember(this.choices.now.sidebar);
  }

  /** Whether the header and the sidebar are hidden. */
  get hidden(): boolean {
    return this.choices.now.drawers_hidden;
  }

  /** What the sidebar is when it is not hidden. */
  get sidebar(): Sidebar {
    return this.choices.now.sidebar;
  }

  /** Whether the large sessions list covers the page. */
  get list(): boolean {
    return this.listFrom !== undefined;
  }

  /** The width of the expanded sidebar on a page `room` wide. */
  width(room: number): number {
    return fitted(this.dragged ?? this.choices.now.sidebar_width, room);
  }

  /**
   * Open sessions drawer (`sessions.focus`), with the keyboard `within` the
   * sidebar or not: opens a closed or hidden one, moves the keyboard into
   * one that is open, and closes the one that has it. Returns where the
   * keyboard goes. Under the large list it does nothing, as every command
   * here but that list's own.
   */
  sessions(within: boolean): Place | undefined {
    if (this.list) {
      return undefined;
    }
    if (!this.hidden && within) {
      this.set("closed");
      return "session";
    }
    this.choices.choose("drawers_hidden", false);
    this.set(this.open);
    return "sidebar";
  }

  /** Swaps the expanded and the collapsed sidebar. The keyboard stays where it is. */
  collapse(): void {
    this.set(this.sidebar === "collapsed" ? "expanded" : "collapsed");
  }

  /** Hide all drawers (`drawers.toggle`): hides them, or brings them back as they were. */
  drawers(): Place | undefined {
    if (this.list) {
      return undefined;
    }
    this.choices.choose("drawers_hidden", !this.hidden);
    return "session";
  }

  /** Open sessions list (`sessions.large`), with the keyboard in `from`. */
  openList(from: Place): void {
    this.listFrom ??= from;
  }

  /** Closes the large list and returns where the keyboard goes: where it was. */
  closeList(): Place | undefined {
    const from = this.listFrom;
    this.listFrom = undefined;
    return from;
  }

  /** The user drags the sidebar's edge, which is at `width` now. */
  drag(width: number, room: number): void {
    this.dragged = fitted(width, room);
  }

  /** The user let go of the edge, so the width is chosen. */
  drop(): void {
    this.choices.choose("sidebar_width", this.dragged ?? this.choices.now.sidebar_width);
    this.dragged = undefined;
  }

  /** The drag was taken from the user, and chose nothing. */
  cancel(): void {
    this.dragged = undefined;
  }

  /** Makes the expanded sidebar `by` pixels wider, as it is on a page `room` wide. */
  widen(by: number, room: number): void {
    if (this.sidebar === "expanded") {
      this.choices.choose("sidebar_width", fitted(this.width(room) + by, room));
    }
  }

  private set(sidebar: Sidebar): void {
    this.choices.choose("sidebar", sidebar);
    this.remember(sidebar);
  }

  private remember(sidebar: Sidebar): void {
    if (sidebar !== "closed") {
      this.open = sidebar;
    }
  }
}
